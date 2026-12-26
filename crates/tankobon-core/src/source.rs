//! Where a series comes from. A series is known by `(source, url)`, the pair Suwayomi and Mihon use too, so
//! an id survives a reinstall and clients that key their own notes on it (`<source id>:<series url>`) keep working.

use serde::{Deserialize, Serialize};
use std::fmt;

/// A source's id. Tachiyomi extensions use a signed 64-bit hash of `"{name}/{lang}/{version}"`; the native
/// sources use fixed ids of their own: `0` is the local library, as in Mihon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SourceId(pub i64);

impl SourceId {
    pub const LOCAL: SourceId = SourceId(0);
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A series' identity: its source and the source's own path for it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SeriesKey {
    pub source: SourceId,
    pub url: String,
}

impl fmt::Display for SeriesKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.source, self.url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_prints_as_clients_store_it() {
        let k = SeriesKey { source: SourceId(2499283573021220255), url: "/title/abc".into() };
        assert_eq!(k.to_string(), "2499283573021220255:/title/abc");
        assert_eq!(SeriesKey { source: SourceId::LOCAL, url: "Berserk".into() }.to_string(), "0:Berserk");
    }
}
