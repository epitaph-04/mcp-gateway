use std::sync::RwLock;
use std::time::{Duration, Instant};

use rmcp::model::{Prompt, Resource, Tool};

use crate::config::CacheConfig;

/// A cached value with a TTL.
struct CachedEntry<T> {
    data: T,
    cached_at: Instant,
    ttl: Duration,
}

impl<T> CachedEntry<T> {
    fn is_expired(&self) -> bool {
        self.cached_at.elapsed() > self.ttl
    }
}

/// TTL-based cache for tool, resource, and prompt lists.
pub struct CacheLayer {
    tools: RwLock<Option<CachedEntry<Vec<Tool>>>>,
    resources: RwLock<Option<CachedEntry<Vec<Resource>>>>,
    prompts: RwLock<Option<CachedEntry<Vec<Prompt>>>>,
    tool_ttl: Duration,
    resource_ttl: Duration,
    prompt_ttl: Duration,
}

impl CacheLayer {
    pub fn new(config: &CacheConfig) -> Self {
        Self {
            tools: RwLock::new(None),
            resources: RwLock::new(None),
            prompts: RwLock::new(None),
            tool_ttl: Duration::from_secs(config.tool_list_ttl_secs),
            resource_ttl: Duration::from_secs(config.resource_list_ttl_secs),
            prompt_ttl: Duration::from_secs(config.prompt_list_ttl_secs),
        }
    }

    /// Get cached tools, if present and not expired.
    pub fn get_tools(&self) -> Option<Vec<Tool>> {
        let lock = self.tools.read().ok()?;
        let entry = lock.as_ref()?;
        if entry.is_expired() {
            None
        } else {
            Some(entry.data.clone())
        }
    }

    /// Store tools in the cache.
    pub fn set_tools(&self, tools: Vec<Tool>) {
        if let Ok(mut lock) = self.tools.write() {
            *lock = Some(CachedEntry {
                data: tools,
                cached_at: Instant::now(),
                ttl: self.tool_ttl,
            });
        }
    }

    /// Invalidate the tool cache.
    pub fn invalidate_tools(&self) {
        if let Ok(mut lock) = self.tools.write() {
            *lock = None;
        }
    }

    /// Get cached resources, if present and not expired.
    pub fn get_resources(&self) -> Option<Vec<Resource>> {
        let lock = self.resources.read().ok()?;
        let entry = lock.as_ref()?;
        if entry.is_expired() {
            None
        } else {
            Some(entry.data.clone())
        }
    }

    /// Store resources in the cache.
    pub fn set_resources(&self, resources: Vec<Resource>) {
        if let Ok(mut lock) = self.resources.write() {
            *lock = Some(CachedEntry {
                data: resources,
                cached_at: Instant::now(),
                ttl: self.resource_ttl,
            });
        }
    }

    /// Invalidate the resource cache.
    pub fn invalidate_resources(&self) {
        if let Ok(mut lock) = self.resources.write() {
            *lock = None;
        }
    }

    /// Get cached prompts, if present and not expired.
    pub fn get_prompts(&self) -> Option<Vec<Prompt>> {
        let lock = self.prompts.read().ok()?;
        let entry = lock.as_ref()?;
        if entry.is_expired() {
            None
        } else {
            Some(entry.data.clone())
        }
    }

    /// Store prompts in the cache.
    pub fn set_prompts(&self, prompts: Vec<Prompt>) {
        if let Ok(mut lock) = self.prompts.write() {
            *lock = Some(CachedEntry {
                data: prompts,
                cached_at: Instant::now(),
                ttl: self.prompt_ttl,
            });
        }
    }

    /// Invalidate the prompt cache.
    pub fn invalidate_prompts(&self) {
        if let Ok(mut lock) = self.prompts.write() {
            *lock = None;
        }
    }
}
