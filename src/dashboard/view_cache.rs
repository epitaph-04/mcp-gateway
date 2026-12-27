//! Data a mounted tab has loaded, kept so that re-rendering does not load it again.

use std::collections::VecDeque;
use std::sync::Mutex;

const MAX_VIEWS: usize = 100;

pub struct ViewCache<T>(Mutex<VecDeque<(String, T)>>);

impl<T: Clone + Default> ViewCache<T> {
    pub const fn new() -> Self {
        Self(Mutex::new(VecDeque::new()))
    }

    pub fn load(&self, view: &str) -> T {
        let views = self.0.lock().unwrap();
        views.iter().find(|(id, _)| id == view).map(|(_, v)| v.clone()).unwrap_or_default()
    }

    /// Store a view's data, forgetting the least recently stored view when full.
    pub fn store(&self, view: &str, value: T) {
        let mut views = self.0.lock().unwrap();
        views.retain(|(id, _)| id != view);
        views.push_back((view.to_owned(), value));
        if views.len() > MAX_VIEWS {
            views.pop_front();
        }
    }
}
