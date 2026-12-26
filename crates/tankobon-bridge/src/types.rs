//! What travels over the wire: the extension API's own shapes (`SManga`, `SChapter`, `Page`, `FilterList`) in
//! JSON, with Tachiyomi's field names in snake case. See `docs/BRIDGE.md`.

use serde::{Deserialize, Serialize};

/// An installed extension, as the sidecar reads it from its APK.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExtensionInfo {
    /// Android package name, e.g. `eu.kanade.tachiyomi.extension.all.mangadex`.
    pub pkg: String,
    pub name: String,
    pub version_name: String,
    pub version_code: i64,
    /// The extensions-lib version it was built for (1.3–1.6 load).
    pub lib_version: f64,
    pub nsfw: bool,
    /// The class (or factory) to load, as the manifest names it.
    pub class: String,
    /// The jar dex2jar made, relative to the sidecar's data folder.
    pub jar: String,
    #[serde(default)]
    pub sources: Vec<SourceInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SourceInfo {
    /// Tachiyomi's source id: a hash of name, language and version. Stable; atlas keys notes on it.
    pub id: i64,
    pub name: String,
    pub lang: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub supports_latest: bool,
    /// The source has settings (`ConfigurableSource`).
    #[serde(default)]
    pub configurable: bool,
}

/// Where an extension is loaded from: sent with every source call so the sidecar holds no registry of its own.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExtRef {
    pub jar: String,
    pub class: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct RemoteManga {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Comma separated, as the source gives it.
    #[serde(default)]
    pub genre: Option<String>,
    /// 0 unknown, 1 ongoing, 2 completed, 3 licensed, 4 publishing finished, 5 cancelled, 6 on hiatus.
    #[serde(default)]
    pub status: i32,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub initialized: bool,
    /// Extension-lib 1.6's scratch object: kept and sent back untouched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memo: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MangaPage {
    pub mangas: Vec<RemoteManga>,
    pub has_next_page: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct RemoteChapter {
    pub url: String,
    pub name: String,
    /// Milliseconds since 1970; 0 when the source gives none.
    #[serde(default)]
    pub date_upload: i64,
    /// -1 when the source gives none (tankobon then recognises it from the name).
    #[serde(default = "minus_one")]
    pub chapter_number: f64,
    #[serde(default)]
    pub scanlator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memo: Option<serde_json::Value>,
}

fn minus_one() -> f64 {
    -1.0
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct RemotePage {
    pub index: i32,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub image_url: Option<String>,
}

/// An image the sidecar fetched (through the extension's own HTTP client: its headers, interceptors and
/// descramblers apply) and left in a file for the server to stream and delete.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FetchedImage {
    pub path: String,
    #[serde(default)]
    pub mime: Option<String>,
    pub size: u64,
}

/// A series' details and chapters, as `update` returns them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SeriesUpdate {
    pub manga: RemoteManga,
    pub chapters: Vec<RemoteChapter>,
}
