# Memory

The aim is at most **60 MB at rest and 150 MB while downloading** for the server. The extension helper is separate: it runs only
while an extension is in use, with a fixed heap. All figures are resident memory (RSS).

## The server

Measured early (December 2026), on release builds; not yet with a large library or while downloading.

| Library | After | Memory |
|---|---|---|
| empty | 200 API requests | 5.8 MB |
| 3 series | a scan, page requests and one JPEG XL page decoded | 14.3 MB |

## The extension helper

Java 25 and the MangaDex extension: start, install, 3 pages of popular series, 6 covers, a chapter list, 10 page images.

| setup | start | idle | after the session |
|---|---|---|---|
| first version: `-Xmx192m`, serial GC, C1 only, GraalJS on the class path | 1.1 s | 128 MB | 162 MB |
| + heap starting at 8 MB and shrinking, compact headers, small code cache, 2 malloc arenas, native trim | 0.9 s | 87 MB | 120 MB |
| + AOT cache (second and later starts) | 0.3–0.5 s | 101 MB (the cache is a mapped file, counted in RSS but shared and reclaimable) | 121 MB |

Heap in use after the session is about 20–25 MB. Of the 65 MB the JVM commits at idle, 23 MB is heap, 14 MB class
metadata (4,300 classes: Android stubs, OkHttp, Koin, Kotlin), 15 MB the shared class archive; the rest is code, threads
and symbols. The server itself stayed at about 11 MB with the helper running.

The helper on disk went from 154 MB to 83 MB. GraalJS (80 MB, replaced by QuickJS in the server) and the appdirs
library (JNA, 3 MB) are gone. What's left is mostly the Android API stubs (19 MB, which extensions call), ICU (15 MB,
for Android's date formats) and BouncyCastle (7 MB, which some extensions' crypto needs).
