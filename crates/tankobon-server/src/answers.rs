//! Answers from sources, remembered for a while, so going back to a list or reopening a series does not start
//! the extension sidecar again (it costs a JVM start and its memory). Small: at most [`MAX`] answers, the oldest
//! dropped first; everything is forgotten when an extension is installed, updated or removed.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX: usize = 128;

/// A browse or search page.
pub const LISTS: Duration = Duration::from_secs(15 * 60);
/// A series' details and chapter list.
pub const SERIES: Duration = Duration::from_secs(15 * 60);
/// A chapter's page list (image addresses can expire, so not for long).
pub const PAGES: Duration = Duration::from_secs(30 * 60);
/// A source's filters (they change only with the extension).
pub const FILTERS: Duration = Duration::from_secs(24 * 3600);

#[derive(Default)]
pub struct Answers {
    map: Mutex<HashMap<String, (Instant, Value)>>,
}

impl Answers {
    pub fn get(&self, key: &str, fresh_for: Duration) -> Option<Value> {
        let map = self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        map.get(key).filter(|(at, _)| at.elapsed() < fresh_for).map(|(_, v)| v.clone())
    }

    pub fn put(&self, key: String, v: Value) {
        let mut map = self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if map.len() >= MAX
            && !map.contains_key(&key)
            && let Some(oldest) = map.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone())
        {
            map.remove(&oldest);
        }
        map.insert(key, (Instant::now(), v));
    }

    pub fn clear(&self) {
        self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn remembers_expires_and_drops_the_oldest() {
        let a = Answers::default();
        a.put("x".into(), json!(1));
        assert_eq!(a.get("x", LISTS), Some(json!(1)));
        assert_eq!(a.get("x", Duration::ZERO), None);
        for i in 0..MAX + 5 {
            a.put(format!("k{i}"), json!(i));
        }
        assert_eq!(a.get("x", LISTS), None, "the oldest went first");
        assert_eq!(a.get(&format!("k{}", MAX + 4), LISTS), Some(json!(MAX + 4)));
        a.clear();
        assert_eq!(a.get("k5", LISTS), None);
    }
}
