# Prepare: raw volumes into library chapters

Volumes as they are obtained (CBZ, ZIP, CBR, RAR, or folders of pages) become one CBZ per chapter, with JPEG XL pages, a
`ComicInfo.xml` and a title. Nothing is written before the plan has been reviewed. The screen is More › Prepare; chapters
downloaded from a source are never converted.

    tankobon serve --raw /path/to/raw ...        (or TANKOBON_RAW)

The raw folder is only read; mount it read-only if you like. No request can name a path outside it, not even through a link.

## Outside programs

| Program | For | Without it |
|---|---|---|
| `cjxl` (libjxl) | converting pages | volumes can be reviewed, not queued |
| `bsdtar` (libarchive) | CBR and RAR | those volumes give an error |
| `tesseract` with English | reading contents pages | suggestions come from blank and title pages only |

JPEG XL, WebP, PNG and JPEG are decoded in Rust, so `djxl`, `dwebp` and `ffmpeg` are not needed.

## Finding the chapters

The first of these that fits (`tankobon-prepare/src/detect.rs`):

1. marks set by hand;
2. `c012` in nearly every page's name. A page without one (credits) stays with the page before it;
3. a folder for each chapter;
4. page numbers that start again;
5. one chapter, with its number from the file's name if it has one.

Pages before the first mark (cover, contents) become a chapter just below it, such as 0.5, "Extras".

**Marks** are set on the pages themselves. Suggestions come from blank pages, title pages, and a contents page read with
tesseract. A contents page gives printed page numbers; one offset turns them into files. It is the offset that puts most
chapters exactly on a page that looks like a start; a page early counts half. The offset can be changed by hand. Nothing is
applied unasked.

**Titles** come from a pasted list or page, or from Wikipedia, MangaDex and Fandom, in that order: "List of X chapters" exists only
under the exact name, while a search on MangaDex also finds namesakes. Only the series' name is sent. The titles a job
is queued with are remembered for that series.

## Conversion

By default each page is judged by its first bytes, not its extension (`recipe.rs`):

| Page | What is tried |
|---|---|
| JPEG of low quality | the reversible transcode |
| other JPEG | transcode, modular and VarDCT, quickly (effort 3); the best is then encoded for real |
| PNG, lossless WebP | lossless |
| lossy WebP | lossless and modular |
| animated WebP, JPEG XL, AVIF | nothing: kept as they are |

An exact method wins unless a lossy one is more than 5 % smaller. **A page never gets bigger**: when nothing shrinks it, the
original is kept, as it is when `cjxl` fails on it (counted in the job's result). Effort matters for lossless pages: low effort
can come out larger than the PNG, and then the PNG is kept.

One method for every page can be chosen instead.

## The job

- One job at a time, in order. Each volume is unpacked into a work folder, converted, packed; then its work is deleted.
- Files: `<library>/<Series>/Chapter 012.5 (V03) - Title.cbz`, and `cover.jpg` from the first page if there is none.
- **Pausing loses nothing**: finished chapters stay, and finished pages are found again. A job that was running when the server
  stopped is paused. Results get their final name only when whole.
- A chapter already in the library (same number and volume, whatever its title) is kept. Only *Start over* replaces them.
- Refused before anything is written: two chapters with one name, a series folder that belongs to an online source, and a library
  inside the raw folder being prepared.
- Work and logs are in `<data>/cache/prepare`: `job-<id>/`, `job-<id>.log`. The queue is in the database.

## Not done

- Contents pages are read in English only; other languages often still work, since numbers matter most.
- What kind a page in a RAR is, is known only once it is unpacked, so the preview cannot say.

This is the Manga tab of coldstore, by the same author, moved here. Differences: no Python, `djxl` or `dwebp`; chapters are
recognised by number, not by whole file name; pages without a chapter mark are no longer dropped; a run looks nothing up online.
