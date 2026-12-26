# Prepare: raw volumes into library chapters

Volumes as they are obtained (CBZ, ZIP, CBR, RAR, or folders of pages) become one CBZ per chapter, with JPEG XL pages, a
`ComicInfo.xml` and a title. Nothing is written before the plan has been reviewed. The screen is More › Prepare; chapters
downloaded from a source are never converted.

```sh
tankobon serve --raw /path/to/raw …   # or TANKOBON_RAW
```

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

**Marks** are set on the pages themselves (*Mark chapters*): one large page at a time, or all of them small.

| Key | |
|---|---|
| ← → | the page before, the next |
| space or Enter | a chapter starts here, or no longer |
| n | the next suggestion |
| c | read this page as the contents page |
| g, r | all pages, one page |

- Suggestions come from blank pages, title pages, and a contents page read with tesseract. A volume of more than 60 pages that
  says nothing about its chapters is looked at as soon as the folder is opened. Nothing is applied unasked.
- A title page with only a few words on it is a start, not a blank page (`classify`): it fills some rows, a page number does not.
- In a volume without clues nothing is marked at first, so the first mark is the first chapter and the pages before it are extras.
- The contents page's numbers, titles and pages can be corrected, and lines that were not understood added. One offset turns printed
  pages into files. At first it is the one that puts most chapters exactly on a page that looks like a start (a page early counts half);
  once two marks agree on another, it follows the marks; typed by hand, it stays. Using the list keeps the marks it does not name.
- A start can be moved by its page number, made an extra (12.5), or added after another. Numbers can go on from the volume before. All
  marks can be replaced by a fixed rhythm, by equal parts, or by another volume's.
- A number that was only counted follows the one before it; one that was found or typed stays. Titles, and chapters left out, go with
  their pages when numbers change.

**Titles** are looked up as the folder is opened (this can be turned off) on Wikipedia, MangaDex and Fandom, in that order: "List of X
chapters" exists only under the exact name, while a search on MangaDex also finds namesakes. Words such as "Definitive Edition" are left out of
the name. When a site does not answer, the screen says so. They are offered, not filled in: one
button fills the empty ones, and *Chapter titles* shows each source's title for every chapter, to choose from or to write by hand. A
list or a web page can be pasted, another name looked up, and text replaced in all titles. Only the series' name is sent. The titles
a job is queued with are remembered for that series.

Shift-click a chapter's box to leave out, or take back, every chapter since the last one clicked.

A contents page is read in grey, at twice the size and with more contrast. Sharpening it as well was measured and left out: on 16 drawn,
faint pages (192 lines), 168 lines were read without it and 115 with it.

## Conversion

By default each page is judged by its first bytes, not its extension (`recipe.rs`):

| Page | What is tried |
|---|---|
| JPEG of low quality | the reversible transcode |
| other JPEG | transcode, modular and VarDCT, quickly (effort 3); the best is then encoded for real |
| PNG, lossless WebP | lossless |
| lossy WebP | lossless and modular, on twelve pages of the volume; if none of them shrinks, all keep their original |
| animated WebP, JPEG XL, AVIF | nothing: kept as they are |

An exact method wins unless a lossy one is more than 5 % smaller. **A page never gets bigger**: when nothing shrinks it, the
original is kept, as it is when `cjxl` fails on it (counted in the job's result). Effort matters for lossless pages: low effort
can come out larger than the PNG, and then the PNG is kept.

**What to expect.** Four pages from each of three colour releases in lossy WebP, against the WebP:

| Method | One Piece v105 | One Piece, Definitive v3 | Aposimz v1 |
|---|---|---|---|
| **modular, distance 1, effort 9** (the default) | 67 % | 67 % | 104 %, so kept as it was |
| modular, distance 1, effort 4 | 80 % | 83 % | 134 % |
| VarDCT, distance 1, effort 7 | 78 % | 80 % | 126 % |
| VarDCT, distance 1.5, effort 7 | 63 % | 64 % | 104 % |
| VarDCT, distance 2, effort 7 | 53 % | 54 % | 90 % |

Distance 1 is meant to look the same as the original; a larger one gives up some of that for size. Effort 9 took about seven times as
long as effort 4.

One method for every page can be chosen instead. Pages can also be made faster to open, or to show while they load; both cost some size.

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
- CBR and RAR are supported but have not been tried with a real file.
- What kind a page in a RAR is, is known only once it is unpacked, so the preview cannot say.
