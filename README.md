# tankobon

A self-hosted manga server, written in Rust, with a web reader of its own.

> **Status: early.** Everything below works, but it has not been used for long yet.

What it is:

- **Light.** One process and one SQLite file. A few megabytes of memory at rest, not a Java heap. Sources that
  only exist as Tachiyomi extensions run in a small helper that starts when needed and stops when idle.
- **The files are the truth.** A library of plain folders of `Chapter NNN - Title.cbz` files, each with a
  `ComicInfo.xml`, which Komga, Kavita and Mihon's local source read too. The database is only an index.
- **A reader laid out like Mihon's**: library with categories, updates, history, browse and global search,
  right to left, left to right, vertical and webtoon reading.
- **Speaks Suwayomi's API**, so clients made for Suwayomi keep working.
- **Prepares raw volumes**: turns a folder of scanned volumes into per-chapter CBZs with JPEG XL pages, chapter
  titles and boundaries reviewed before anything is written ([docs/PREPARE.md](docs/PREPARE.md)).
- **JPEG XL and AVIF pages** everywhere: sent as they are to clients that read them, decoded on the server for the rest.

## Running

[docs/INSTALL.md](docs/INSTALL.md) has the container image, with everything it needs.

## Building

```sh
(cd web && npm ci && npm run build)   # the web UI, embedded in the binary
cargo build --release
./target/release/tankobon serve --listen 127.0.0.1:4567 --data ./data
```

**tankobon has no accounts of its own.** As started above, whoever reaches the address can do everything, so keep it on your own
computer or put a sign-in in front. [docs/AUTH.md](docs/AUTH.md) shows how a proxy can let some people in to read only.

`sh tools/check.sh` runs every gate (format, clippy, tests, the web checks and build).

## License

AGPL-3.0-or-later.
