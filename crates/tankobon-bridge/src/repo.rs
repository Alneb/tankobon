//! Extension repositories: the store index Mihon and Suwayomi read (`index.pb`, a gzip'd protobuf). Read here, in
//! Rust, so browsing what can be installed never starts the JVM.
//!
//! The schema follows Suwayomi's `NetworkExtensionStore` (field numbers below). A store either carries its list
//! (field 101) or points to it (field 102: a URL to another `ExtensionList` file).

use std::io::Read;

#[derive(Debug, thiserror::Error)]
pub enum RepoError {
    #[error("not a valid repository index: {0}")]
    Format(&'static str),
    #[error("could not unpack the index: {0}")]
    Gzip(std::io::Error),
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Store {
    pub name: String,
    pub badge_label: String,
    /// The SHA-256 of the key the store's extensions are signed with.
    pub signing_key: String,
    pub website: String,
    pub extensions: Vec<RepoExtension>,
    /// Set when the list lives in another file.
    pub extension_list_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RepoExtension {
    pub name: String,
    pub pkg: String,
    pub apk_url: String,
    pub icon_url: String,
    /// The prebuilt jar (preferred: no dex2jar).
    pub jar_url: Option<String>,
    pub lib_version: String,
    pub version_code: i64,
    pub version_name: String,
    /// 0 unspecified, 1 safe, 2 mixed, 3 NSFW.
    pub content_warning: i32,
    pub sources: Vec<RepoSource>,
}

impl RepoExtension {
    pub fn nsfw(&self) -> bool {
        self.content_warning == 3
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RepoSource {
    pub id: i64,
    pub name: String,
    pub lang: String,
    pub home_url: String,
}

/// Reads an index file, gzip'd or not.
pub fn parse_index(bytes: &[u8]) -> Result<Store, RepoError> {
    let raw = gunzip(bytes)?;
    parse_store(&raw)
}

/// Reads a separate extension list file (a store's field 102 points to one).
pub fn parse_list(bytes: &[u8]) -> Result<Vec<RepoExtension>, RepoError> {
    parse_extension_list(&gunzip(bytes)?)
}

fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, RepoError> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        // An index is a few MB unpacked; refuse anything far bigger.
        flate2::read::GzDecoder::new(bytes).take(64 << 20).read_to_end(&mut out).map_err(RepoError::Gzip)?;
        Ok(out)
    } else {
        Ok(bytes.to_vec())
    }
}

fn parse_store(b: &[u8]) -> Result<Store, RepoError> {
    let mut s = Store::default();
    for f in Fields::new(b) {
        let (n, v) = f?;
        match (n, v) {
            (1, Value::Bytes(x)) => s.name = text(x),
            (2, Value::Bytes(x)) => s.badge_label = text(x),
            (3, Value::Bytes(x)) => s.signing_key = text(x),
            (4, Value::Bytes(x)) => {
                for g in Fields::new(x) {
                    if let (1, Value::Bytes(w)) = g? {
                        s.website = text(w);
                    }
                }
            }
            (101, Value::Bytes(x)) => s.extensions = parse_extension_list(x)?,
            (102, Value::Bytes(x)) => s.extension_list_url = Some(text(x)),
            _ => {}
        }
    }
    Ok(s)
}

fn parse_extension_list(b: &[u8]) -> Result<Vec<RepoExtension>, RepoError> {
    let mut out = Vec::new();
    for f in Fields::new(b) {
        if let (1, Value::Bytes(x)) = f? {
            out.push(parse_extension(x)?);
        }
    }
    Ok(out)
}

fn parse_extension(b: &[u8]) -> Result<RepoExtension, RepoError> {
    let mut e = RepoExtension::default();
    for f in Fields::new(b) {
        match f? {
            (1, Value::Bytes(x)) => e.name = text(x),
            (2, Value::Bytes(x)) => e.pkg = text(x),
            (3, Value::Bytes(x)) => {
                for g in Fields::new(x) {
                    match g? {
                        (1, Value::Bytes(y)) => e.apk_url = text(y),
                        (2, Value::Bytes(y)) => e.icon_url = text(y),
                        (501, Value::Bytes(y)) => e.jar_url = Some(text(y)),
                        _ => {}
                    }
                }
            }
            (4, Value::Bytes(x)) => e.lib_version = text(x),
            (5, Value::Varint(v)) => e.version_code = v as i64,
            (6, Value::Bytes(x)) => e.version_name = text(x),
            (7, Value::Varint(v)) => e.content_warning = i32::try_from(v).unwrap_or(0),
            (8, Value::Bytes(x)) => e.sources.push(parse_source(x)?),
            _ => {}
        }
    }
    if e.pkg.is_empty() {
        return Err(RepoError::Format("an extension without a package name"));
    }
    Ok(e)
}

fn parse_source(b: &[u8]) -> Result<RepoSource, RepoError> {
    let mut s = RepoSource::default();
    for f in Fields::new(b) {
        match f? {
            // int64 on the wire: negative ids are ten-byte varints, two's complement.
            (1, Value::Varint(v)) => s.id = v as i64,
            (2, Value::Bytes(x)) => s.name = text(x),
            (3, Value::Bytes(x)) => s.lang = text(x),
            (4, Value::Bytes(x)) => s.home_url = text(x),
            _ => {}
        }
    }
    Ok(s)
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim().to_owned()
}

// A minimal protobuf reader: varints and length-delimited fields, fixed ones skipped. ------------------------------

enum Value<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Fixed,
}

struct Fields<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Fields<'a> {
    fn new(b: &'a [u8]) -> Self {
        Fields { b, at: 0 }
    }

    fn varint(&mut self) -> Result<u64, RepoError> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = *self.b.get(self.at).ok_or(RepoError::Format("cut off in a number"))?;
            self.at += 1;
            v |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(RepoError::Format("a number too long"))
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], RepoError> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.b.len()).ok_or(RepoError::Format("cut off in a field"))?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Result<(u64, Value<'a>), RepoError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.at >= self.b.len() {
            return None;
        }
        let step = (|| {
            let key = self.varint()?;
            let v = match key & 7 {
                0 => Value::Varint(self.varint()?),
                1 => {
                    self.take(8)?;
                    Value::Fixed
                }
                2 => {
                    let n = usize::try_from(self.varint()?).map_err(|_| RepoError::Format("a field too long"))?;
                    Value::Bytes(self.take(n)?)
                }
                5 => {
                    self.take(4)?;
                    Value::Fixed
                }
                _ => return Err(RepoError::Format("unknown wire type")),
            };
            Ok((key >> 3, v))
        })();
        if step.is_err() {
            // Stop after an error instead of reading garbage.
            self.at = self.b.len();
        }
        Some(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return;
            }
            out.push(b | 0x80);
        }
    }

    fn field(n: u64, bytes: &[u8], out: &mut Vec<u8>) {
        varint(n << 3 | 2, out);
        varint(bytes.len() as u64, out);
        out.extend_from_slice(bytes);
    }

    fn num(n: u64, v: u64, out: &mut Vec<u8>) {
        varint(n << 3, out);
        varint(v, out);
    }

    #[test]
    fn a_store_with_one_extension() {
        let mut src = Vec::new();
        num(1, (-42i64) as u64, &mut src);
        field(2, b"MangaDex", &mut src);
        field(3, b"en", &mut src);
        let mut res = Vec::new();
        field(1, b"https://x/a.apk", &mut res);
        field(2, b"https://x/a.png", &mut res);
        field(501, b"https://x/a.jar", &mut res);
        let mut ext = Vec::new();
        field(1, b"MangaDex", &mut ext);
        field(2, b"eu.kanade.tachiyomi.extension.all.mangadex", &mut ext);
        field(3, &res, &mut ext);
        field(4, b"1.6", &mut ext);
        num(5, 7, &mut ext);
        field(6, b"1.6.7", &mut ext);
        num(7, 2, &mut ext);
        field(8, &src, &mut ext);
        let mut list = Vec::new();
        field(1, &ext, &mut list);
        let mut store = Vec::new();
        field(1, b"Keiyoushi", &mut store);
        field(3, b"9add", &mut store);
        // An unknown fixed64 field is skipped.
        varint(9 << 3 | 1, &mut store);
        store.extend_from_slice(&[0; 8]);
        field(101, &list, &mut store);
        let s = parse_index(&store).expect("parse");
        assert_eq!(s.name, "Keiyoushi");
        assert_eq!(s.signing_key, "9add");
        let e = &s.extensions[0];
        assert_eq!(e.jar_url.as_deref(), Some("https://x/a.jar"));
        assert_eq!((e.version_code, e.version_name.as_str(), e.lib_version.as_str()), (7, "1.6.7", "1.6"));
        assert!(!e.nsfw());
        assert_eq!(e.sources[0].id, -42);
        assert_eq!(e.sources[0].lang, "en");
        // Cut short: an error, not a panic.
        assert!(parse_index(&store[..store.len() - 3]).is_err());
    }

    #[test]
    fn the_real_keiyoushi_index_when_given() {
        let Some(p) = std::env::var_os("TANKOBON_TEST_INDEX") else { return };
        let s = parse_index(&std::fs::read(p).expect("read")).expect("parse");
        assert!(s.extensions.len() > 100, "{}", s.extensions.len());
        let md = s.extensions.iter().find(|e| e.pkg.ends_with(".all.mangadex")).expect("mangadex");
        assert!(md.jar_url.as_deref().is_some_and(|u| u.ends_with(".jar")));
        assert!(md.sources.iter().any(|x| x.id == 2_499_283_573_021_220_255));
    }
}
