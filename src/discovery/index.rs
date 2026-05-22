use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dashmap::DashMap;
use fastembed::{EmbeddingModel, InitOptions, TextEmbedding};
use rmcp::model::Tool;
use serde::Serialize;

use crate::config::{ToolDiscoveryConfig, ToolOverride};

/// A tool stored in the index alongside its precomputed embedding vector.
struct IndexedTool {
    name: String,
    description: String,
    /// The full Tool object so we can return its inputSchema.
    tool: Tool,
    embedding: Vec<f32>,
}

/// Per-user cached tool index with TTL.
struct CachedUserIndex {
    entries: Vec<IndexedTool>,
    created_at: Instant,
}

/// Result returned to the LLM from a semantic search.
#[derive(Debug, Clone, Serialize)]
pub struct ToolSearchResult {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub score: f32,
}

/// Build enriched embedding text from a tool's name, description, and input schema.
fn build_embedding_text(tool: &Tool, overrides: &HashMap<String, ToolOverride>) -> String {
    let name = tool.name.as_ref();
    let desc = tool.description.as_deref().unwrap_or("");
    let mut text = format!("{}: {}", name, desc);

    if let Some(properties) = tool.input_schema.get("properties").and_then(|p| p.as_object()) {
        let params: Vec<String> = properties
            .iter()
            .map(|(param_name, param_schema)| {
                let param_type = param_schema.get("type").and_then(|t| t.as_str()).unwrap_or("any");
                let param_desc = param_schema.get("description").and_then(|d| d.as_str()).unwrap_or("");
                if param_desc.is_empty() {
                    format!("{} ({})", param_name, param_type)
                } else {
                    format!("{} ({}) - {}", param_name, param_type, param_desc)
                }
            })
            .collect();
        if !params.is_empty() {
            text.push_str("\nParameters: ");
            text.push_str(&params.join(", "));
        }
    }

    if let Some(override_config) = overrides.get(name) {
        if !override_config.keywords.is_empty() {
            text.push_str("\nKeywords: ");
            text.push_str(&override_config.keywords);
        }
    }

    text
}

/// Semantic search index over MCP tools, with per-user caching.
///
/// Each user gets their own embedded tool index based on which tools their
/// token grants access to. Cached entries expire after `cache_ttl`.
pub struct ToolIndex {
    model: Arc<std::sync::Mutex<TextEmbedding>>,
    user_caches: DashMap<String, CachedUserIndex>,
    default_limit: usize,
    min_score: f32,
    cache_ttl: Duration,
    usage_boost_factor: f32,
    overrides: HashMap<String, ToolOverride>,
    usage_counts: DashMap<String, u64>,
}

impl ToolIndex {
    /// Create a new ToolIndex, loading the embedding model.
    pub fn new(config: &ToolDiscoveryConfig) -> Result<Self, crate::error::GatewayError> {
        let model_name = config.model.as_deref().unwrap_or("bge-base-en-v1.5");

        let embedding_model = match model_name {
            "all-MiniLM-L6-v2" => EmbeddingModel::AllMiniLML6V2,
            "bge-base-en-v1.5" => EmbeddingModel::BGEBaseENV15,
            other => {
                return Err(crate::error::GatewayError::ToolDiscoveryError(format!(
                    "Unsupported embedding model: {}",
                    other
                )));
            }
        };

        let model = TextEmbedding::try_new(
            InitOptions::new(embedding_model).with_show_download_progress(true),
        )
        .map_err(|e| {
            crate::error::GatewayError::ToolDiscoveryError(format!(
                "Failed to load embedding model: {}",
                e
            ))
        })?;

        let cache_ttl = Duration::from_secs(config.cache_ttl_secs.unwrap_or(300));

        Ok(Self {
            model: Arc::new(std::sync::Mutex::new(model)),
            user_caches: DashMap::new(),
            default_limit: config.default_limit.unwrap_or(10),
            min_score: config.min_score.unwrap_or(0.0),
            cache_ttl,
            usage_boost_factor: config.usage_boost_factor.unwrap_or(0.1),
            overrides: config.overrides.clone(),
            usage_counts: DashMap::new(),
        })
    }

    /// Embed a list of texts using the model. Runs on a blocking thread.
    async fn embed_texts(
        &self,
        texts: Vec<String>,
    ) -> Result<Vec<Vec<f32>>, crate::error::GatewayError> {
        let model = Arc::clone(&self.model);
        tokio::task::spawn_blocking(move || {
            let mut model = model.lock().map_err(|e| {
                crate::error::GatewayError::ToolDiscoveryError(format!(
                    "Model lock poisoned: {}",
                    e
                ))
            })?;
            model.embed(texts, None).map_err(|e| {
                crate::error::GatewayError::ToolDiscoveryError(format!(
                    "Embedding failed: {}",
                    e
                ))
            })
        })
        .await
        .map_err(|e| {
            crate::error::GatewayError::ToolDiscoveryError(format!(
                "Embedding task panicked: {}",
                e
            ))
        })?
    }

    /// Build an `IndexedTool` list from raw tools by embedding them.
    async fn build_entries(
        &self,
        tools: Vec<Tool>,
    ) -> Result<Vec<IndexedTool>, crate::error::GatewayError> {
        if tools.is_empty() {
            return Ok(Vec::new());
        }

        let texts: Vec<String> = tools
            .iter()
            .map(|t| build_embedding_text(t, &self.overrides))
            .collect();

        let embeddings = self.embed_texts(texts).await?;

        Ok(tools
            .into_iter()
            .zip(embeddings)
            .map(|(tool, embedding)| {
                let name = tool.name.to_string();
                let description = tool
                    .description
                    .as_deref()
                    .unwrap_or("")
                    .to_string();
                IndexedTool {
                    name,
                    description,
                    tool,
                    embedding,
                }
            })
            .collect())
    }

    /// Check whether the given user has a valid (non-expired) cached index.
    pub fn has_valid_cache(&self, user_id: &str) -> bool {
        self.user_caches
            .get(user_id)
            .map(|entry| entry.created_at.elapsed() < self.cache_ttl)
            .unwrap_or(false)
    }

    /// Rebuild the cached index for a specific user from their visible tools.
    pub async fn rebuild_user(
        &self,
        user_id: &str,
        tools: Vec<Tool>,
    ) -> Result<(), crate::error::GatewayError> {
        let entries = self.build_entries(tools).await?;
        let count = entries.len();

        self.user_caches.insert(
            user_id.to_string(),
            CachedUserIndex {
                entries,
                created_at: Instant::now(),
            },
        );

        tracing::info!(
            user = %user_id,
            count,
            "Tool discovery index built for user"
        );

        Ok(())
    }

    /// Search the index for a specific user.
    /// The caller must ensure the cache is populated (via `has_valid_cache` +
    /// `rebuild_user`) before calling this.
    pub async fn search(
        &self,
        user_id: &str,
        query: &str,
        limit: Option<usize>,
        min_score: Option<f32>,
    ) -> Result<Vec<ToolSearchResult>, crate::error::GatewayError> {
        let query_embedding = self.embed_texts(vec![query.to_string()]).await?;
        let query_vec = &query_embedding[0];

        let limit = limit.unwrap_or(self.default_limit);
        let min_score = min_score.unwrap_or(self.min_score);

        let cache_entry = self.user_caches.get(user_id).ok_or_else(|| {
            crate::error::GatewayError::ToolDiscoveryError(format!(
                "No tool index available for user: {}",
                user_id
            ))
        })?;

        let mut scored: Vec<ToolSearchResult> = cache_entry
            .entries
            .iter()
            .filter_map(|entry| {
                let semantic_score = cosine_similarity(query_vec, &entry.embedding);
                let usage_count = self.usage_counts.get(&entry.name).map(|c| *c).unwrap_or(0);
                let boost = 1.0 + self.usage_boost_factor * ((usage_count as f32) + 1.0).ln();
                let score = semantic_score * boost;
                if score >= min_score {
                    Some(ToolSearchResult {
                        name: entry.name.clone(),
                        description: entry.description.clone(),
                        input_schema: serde_json::to_value(&*entry.tool.input_schema)
                            .unwrap_or_default(),
                        score,
                    })
                } else {
                    None
                }
            })
            .collect();

        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        scored.truncate(limit);

        Ok(scored)
    }

    /// Invalidate all per-user caches. Called when backends signal tool-list changes.
    pub fn invalidate_all(&self) {
        let count = self.user_caches.len();
        self.user_caches.clear();
        if count > 0 {
            tracing::info!(
                count,
                "Cleared all per-user tool discovery caches"
            );
        }
    }

    /// Record a tool call for usage-based boosting.
    pub fn record_usage(&self, tool_name: &str) {
        self.usage_counts
            .entry(tool_name.to_string())
            .and_modify(|c| *c += 1)
            .or_insert(1);
    }

    /// List all cached user indexes with their tool count and age.
    pub fn list_caches(&self) -> Vec<(String, usize, u64)> {
        self.user_caches.iter().map(|entry| {
            let user = entry.key().clone();
            let count = entry.value().entries.len();
            let age_secs = entry.value().created_at.elapsed().as_secs();
            (user, count, age_secs)
        }).collect()
    }
}

/// Compute cosine similarity between two vectors.
fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }
    dot / (norm_a * norm_b)
}
