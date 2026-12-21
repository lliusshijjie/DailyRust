use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StackMetrics {
    pub total_requests: usize,
    pub succeeded: usize,
    pub retried: usize,
    pub timed_out: usize,
    pub shed: usize,
    pub failed: usize,
    pub budget_exhausted: usize,
    pub per_endpoint_hits: BTreeMap<String, usize>,
}

#[derive(Clone, Default)]
pub struct MetricsHandle {
    inner: Arc<Mutex<StackMetrics>>,
}

impl MetricsHandle {
    pub fn record_hit(&self, endpoint: &str) {
        let mut m = self.inner.lock().unwrap();
        *m.per_endpoint_hits.entry(endpoint.to_string()).or_insert(0) += 1;
    }

    pub fn inc(&self, f: impl FnOnce(&mut StackMetrics)) {
        let mut m = self.inner.lock().unwrap();
        f(&mut m);
    }

    pub fn snapshot(&self) -> StackMetrics {
        self.inner.lock().unwrap().clone()
    }
}
