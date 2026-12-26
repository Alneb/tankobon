# Architecture

One program that serves the API and the web UI, and a helper in Java that it starts when an extension is needed.

| Part | Owns |
|---|---|
| `crates/tankobon` | the program: command line and settings |
| `crates/tankobon-server` | HTTP: its own API, Suwayomi's, guest links, sign-in, the web UI; downloads, library updates and the Prepare queue |
| `crates/tankobon-store` | the SQLite index and its migrations |
| `crates/tankobon-files` | the library on disk: scanning folders, reading and writing CBZs, decoding pages, the page cache |
| `crates/tankobon-core` | shared types: sources, chapter numbers and how they are read from names, `ComicInfo.xml` |
| `crates/tankobon-bridge` | starting, asking and stopping the helper; extension repositories; the JavaScript engine for extensions |
| `crates/tankobon-prepare` | raw volumes into chapters; knows neither the database nor the library's index |
| `crates/tankobon-import` | reading Suwayomi's and Mihon's backups |
| `bridge/` | the helper itself, in Kotlin ([The extension helper](BRIDGE.md)) |
| `web/` | the web UI, in Svelte; built to `web/dist` and embedded in the program |

- **The library folder is the truth.** The index can be made again from it, except for what only it knows: where you are in each
  chapter, categories, and online series without downloads.
- **Only downloads are deleted.** Chapters you put in the library yourself are never changed or removed. *Start over* in Prepare
  replaces the chapters it made.
- **Pages** are streamed from the CBZ as they are, and decoded only for a client that cannot show the format.
- There is no `unsafe` code, and `unwrap` is refused by the checks (`Cargo.toml`, `[workspace.lints]`).
