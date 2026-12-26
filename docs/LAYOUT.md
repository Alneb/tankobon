# The library on disk

```
<library>/
  <Series>/
    series.json          the series' details (source, url, title, authors, status, description, genres)
    cover.jpg
    Chapter 001 - Title.cbz
    Chapter 012.5 - Title.cbz
```

A series downloaded from a source has the same shape. Its `series.json` also has `source` (the source's id, as a
string), `url` (the series' address there) and `chapters` (file name → the chapter's address), so the index can be
rebuilt from the folder; a folder whose `series.json` has no `source` is a series of the library folder itself.
Downloaded chapters are named `<scanlator>_<chapter name>_<hash>.cbz` (as Mihon names them; the hash is six hex
characters of the chapter's address, so two uploads with the same name do not collide), with names made safe for
FAT and SMB. Their pages are stored as `001.jpg`, `002.png`… and their `ComicInfo.xml` carries the title, number,
volume, summary, writer, penciller, translator (the group), genres, language and upload date. While a chapter
downloads, its pages sit in a hidden `.<file>_tmp/` folder beside it, and the CBZ is written as `.<file>.tmp` and
renamed when whole; the scanner skips names that start with a dot.

Each CBZ holds its pages and a `ComicInfo.xml`. Chapter numbers are written with three digits so names sort,
and a decimal only when there is one (`tankobon_core::ChapterNumber`).
