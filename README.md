# tankobon

A self-hosted manga server with its own web reader, written in Rust.

> **Status: early.** Everything below works, but it has not been used for long yet.

- **Reads like Mihon.** A library with categories, updates, history, browse and global search; right to left, left to right,
  vertical and webtoon reading.
- **Your files stay plain files.** A folder per series with a CBZ per chapter, which Komga, Kavita and Mihon's local source read
  too. The database is only an index.
- **Online sources** through Tachiyomi/Mihon extensions, with library updates and downloads. You choose the extension
  repository; none is built in.
- **Has an Android app**, for phones and e-ink readers alike, that also reads offline ([Android](docs/ANDROID.md)).
- **Works with apps made for Suwayomi**, whose API it speaks, and [imports Suwayomi's and Mihon's backups](docs/IMPORT.md).
- **Prepares raw volumes**: finds the chapters, looks up their titles and packs each as a CBZ of JPEG XL pages, after you have
  reviewed the plan ([Prepare](docs/PREPARE.md)).
- **JPEG XL and AVIF pages** are sent as they are to clients that can show them; JPEG XL is decoded on the server for the rest.
- **Guest links** open one series to somebody without an account.
- **Light.** About 15 MB of memory with a small library. Extensions need Java; it runs only while one is in use
  ([measurements](docs/PERF.md)).

## Running

```sh
mkdir -p data library
podman run -d --name tankobon -p 127.0.0.1:4567:4567 \
  -v ./data:/data -v ./library:/library ghcr.io/alneb/tankobon:latest
```

Then open <http://127.0.0.1:4567>. [Installing](docs/INSTALL.md) has the settings, folder permissions and updates.

**tankobon has no accounts of its own.** Started like this, whoever reaches the address can do everything. Keep it on your own
computer, or put a sign-in in front: [Signing in](docs/AUTH.md).

## Building

Rust, and Node 22 for the web UI:

```sh
(cd web && npm ci && npm run build)   # embedded in the binary, so it goes first
cargo build --release
./target/release/tankobon serve --data ./data --library ./library
```

Online sources also need the extension helper ([The extension helper](docs/BRIDGE.md#building)). `sh tools/check.sh` runs every
check: format, clippy, tests, and the web UI's.

## More

[All documentation](docs/INDEX.md) · [What it builds on](docs/CREDITS.md)

## License

AGPL-3.0-or-later. The parts of `bridge/` taken from Suwayomi keep the MPL-2.0 ([what they are](bridge/VENDORED.md)).
