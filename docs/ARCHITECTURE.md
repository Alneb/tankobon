# Architecture

One binary, a Cargo workspace. Crates are added as the steps that need them land; the ones marked *planned* do
not exist yet.

| crate | owns |
|---|---|
| `tankobon-core` | domain types: source ids, series keys, chapter numbers (parsed from names, printed for file names), `ComicInfo.xml` |
| `tankobon-store` | the SQLite index and its migrations |
| `tankobon-server` | HTTP: the API, the embedded web UI |
| `tankobon` | the binary and command line |
| `tankobon-files` *planned* | the library on disk: CBZ/CBR/CB7/folders, page streaming, the decode cache |
| `tankobon-sources` *planned* | the `Source` trait; the local and MangaDex sources |
| `tankobon-bridge` + `bridge/` *planned* | the on-demand JVM helper that runs Tachiyomi extensions |
| `tankobon-jobs` *planned* | downloads, library updates, auto-download |
| `tankobon-prepare` | raw volumes → per-chapter JPEG XL CBZs (PREPARE.md); knows neither the database nor the network |
| `tankobon-gql` *planned* | Suwayomi-compatible GraphQL |
| `tankobon-auth` *planned* | sign-in: password, OIDC, trusted proxy, device tokens |

The web UI (`web/`, Svelte 5 + Vite) is built to `web/dist` and embedded by `tankobon-server/build.rs`; without a
build the server shows a page saying how to make one.
