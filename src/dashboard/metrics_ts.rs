use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use dashmap::DashMap;
use serde::Serialize;

use crate::gateway::{GatewayMetrics, ToolMetric, collect_per_tool_metrics};

const MAX_BUCKETS: usize = 60; // 60 minutes of history

#[derive(Debug, Clone, Serialize)]
pub struct MetricBucket {
    pub timestamp: u64,
    pub calls: u64,
    pub errors: u64,
    pub avg_latency_ms: f64,
}

/// In-memory time-series buffer storing per-tool metrics in 1-minute buckets.
pub struct MetricsTimeSeries {
    /// tool_name -> ring buffer of buckets
    series: DashMap<String, VecDeque<MetricBucket>>,
    /// Previous snapshot of cumulative counters for computing deltas
    prev_snapshot: DashMap<String, (u64, u64, f64)>, // (calls, errors, latency_sum)
}

impl MetricsTimeSeries {
    pub fn new() -> Self {
        Self {
            series: DashMap::new(),
            prev_snapshot: DashMap::new(),
        }
    }

    /// Snapshot current metrics and compute deltas for the current minute.
    pub fn record_tick(&self, metrics: &GatewayMetrics) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let minute = now / 60 * 60; // round to minute

        let per_tool = collect_per_tool_metrics(
            &metrics.tool_call_total,
            &metrics.tool_call_success,
            &metrics.tool_call_failure,
            &metrics.tool_call_duration,
        );

        for tm in &per_tool {
            let key = format!("{}_{}", tm.backend, tm.tool);
            let current_calls = tm.calls;
            let current_errors = tm.failures;
            let current_latency = tm.avg_latency_ms;

            let (prev_calls, prev_errors, _prev_latency) = self.prev_snapshot
                .get(&key)
                .map(|v| *v)
                .unwrap_or((0, 0, 0.0));

            let delta_calls = current_calls.saturating_sub(prev_calls);
            let delta_errors = current_errors.saturating_sub(prev_errors);

            self.prev_snapshot.insert(key.clone(), (current_calls, current_errors, current_latency));

            let mut entry = self.series.entry(key).or_insert_with(VecDeque::new);
            // Update existing bucket for this minute or create new one
            if let Some(last) = entry.back_mut() {
                if last.timestamp == minute {
                    last.calls += delta_calls;
                    last.errors += delta_errors;
                    last.avg_latency_ms = current_latency;
                    continue;
                }
            }
            entry.push_back(MetricBucket {
                timestamp: minute,
                calls: delta_calls,
                errors: delta_errors,
                avg_latency_ms: current_latency,
            });
            if entry.len() > MAX_BUCKETS {
                entry.pop_front();
            }
        }
    }

    /// Get all time-series data for the API response.
    pub fn get_all(&self) -> HashMap<String, Vec<MetricBucket>> {
        self.series.iter()
            .map(|entry| (entry.key().clone(), entry.value().iter().cloned().collect()))
            .collect()
    }
}

/// Spawn a background task that snapshots metrics every 60 seconds.
pub fn start_metrics_collection(
    metrics: Arc<GatewayMetrics>,
    time_series: Arc<MetricsTimeSeries>,
    cancel: tokio_util::sync::CancellationToken,
) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(60));
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = interval.tick() => {
                    time_series.record_tick(&metrics);
                }
            }
        }
    });
}
