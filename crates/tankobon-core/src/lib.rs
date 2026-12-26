//! Domain types shared by every tankobon crate. Pure: no I/O, no database, no network.

pub mod chapter;
pub mod comicinfo;
pub mod proto;
pub mod recognition;
pub mod source;

pub use chapter::ChapterNumber;
pub use comicinfo::ComicInfo;
pub use source::{SeriesKey, SourceId};
