//! Prepare: a folder of raw volumes (CBZ, ZIP, CBR, RAR or image folders) becomes one CBZ per chapter with JPEG XL
//! pages. The design and the measurements behind it are in docs/PREPARE.md. Ported from coldstore (same author and
//! licence).
//!
//! - [`scan()`] finds the chapters from names alone; nothing is written, and it is what the owner reviews.
//! - [`analysis`] suggests chapter starts from the pages themselves when the names say nothing.
//! - [`titles`] looks chapter titles up.
//! - [`run()`] converts and packs exactly what was reviewed. The source is never written to.
//!
//! This crate knows no database and no network: titles are fetched through a function it is given.

pub mod analysis;
pub mod convert;
pub mod detect;
pub mod pages;
pub mod recipe;
pub mod run;
pub mod scan;
pub mod titles;

pub use convert::{Conversion, JpegMode};
pub use detect::{Breaks, ChapterKey};
pub use run::{JobOptions, Outcome, Report, run};
pub use scan::{Scan, ScanOptions, scan};

#[derive(Debug, thiserror::Error)]
pub enum PrepareError {
    /// Something the person asking can fix.
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("cannot read the archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("{0}")]
    Files(#[from] tankobon_files::FilesError),
    #[error("{0}")]
    Tool(String),
    /// Asked to stop: what is finished so far is kept.
    #[error("stopped")]
    Stopped,
}

pub(crate) fn invalid<T>(m: impl Into<String>) -> Result<T, PrepareError> {
    Err(PrepareError::Invalid(m.into()))
}

/// The outside programs, and whether they are here.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Tools {
    /// Encodes JPEG XL; nothing converts without it.
    pub cjxl: bool,
    /// Reads RAR and CBR.
    pub bsdtar: bool,
    /// Reads contents pages.
    pub tesseract: bool,
}

impl Tools {
    pub fn find() -> Self {
        let here = |name: &str| std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()));
        Tools { cjxl: here("cjxl"), bsdtar: here("bsdtar"), tesseract: here("tesseract") }
    }
}
