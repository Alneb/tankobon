# The extension helper

Online sources are Tachiyomi-family extensions: Android code that only a JVM can run. tankobon runs them in a separate
process, the helper or **sidecar** (`bridge/`, Kotlin), so the server itself stays small and the JVM's memory is spent only while
an online source is in use.

## Building

The container image has it. Otherwise, with a JDK 25:

```sh
(cd bridge && ./gradlew dist)      # writes bridge/build/bridge
tankobon serve --bridge bridge/build/bridge …
```

## Life cycle

- Started by the first call that needs it (browse, search, an update or a download on an online source). The library,
  the reader and local series never start it.
- Stopped after 5 minutes with no call in flight: the server closes its stdin, the sidecar exits; a kill follows after
  5 s if it has not (120 s on the start that records the AOT cache, below).
- Fixed limits, tuned for memory (`BridgeConfig::java`; numbers in `PERF.md`):
  - the heap is capped at 192 MB rather than a share of the host's RAM; it starts at 8 MB and shrinks after
    collections (`-Xms8m -XX:MinHeapFreeRatio=10 -XX:MaxHeapFreeRatio=30`);
  - the serial collector; the quick JIT tier only, on one compiler thread, with a 24 MB code cache;
  - compact object headers, 512 KB thread stacks, `MALLOC_ARENA_MAX=2`, the native heap trimmed every 2 s;
  - `-XX:+ExitOnOutOfMemoryError`; JVM logging goes to stderr.

  Java 25 is the target. On Java 21–24 the flags it lacks are skipped (`-XX:+IgnoreUnrecognizedVMOptions`), so it
  still runs, only bigger and slower to start.
- **AOT cache** (Java 25): the first start records which classes the sidecar loads and writes them, already parsed
  and linked, to `<data>/bridge/aot/bridge-<key>.aot` as it exits. Later starts map that file in and take about 0.3–0.5 s
  instead of about 1.1 s. The key covers the jar and the Java binary, so a new build or a new Java records a fresh
  cache and the old one is deleted. Extensions themselves aren't in it: Java caches only classes from its own class
  path.
- A crash fails the calls in flight; the next call starts a fresh one.
- Extensions are loaded when one of their sources is first used, and the least recently used are let go past 8.
- No WebView/Chromium. Cloudflare-protected sites go through an optional FlareSolverr (`--flaresolverr <url>`).
- No JavaScript engine either: see "Calls from the sidecar" below.
- The server remembers answers for a while, so going back to a list or reopening a series doesn't start the sidecar
  again: browse and search pages for 15 minutes, a series' details and chapters for 15 minutes (`fresh: true`, the
  page's refresh button, skips that), filter lists for a day. Installing, updating or removing an extension clears
  them (`crates/tankobon-server/src/answers.rs`).

Server side: `crates/tankobon-bridge` (`Bridge`, `BridgeConfig::java`).

## Wire

JSON, one object per line. Requests on the sidecar's stdin, replies on its stdout; logs and anything extensions print go
to stderr. Requests run concurrently and replies come back in any order.

```
→ {"id": 7, "method": "popular", "params": {"ext": {"jar": "…", "class": "…"}, "source": 2499283573021220255, "page": 1}}
← {"id": 7, "result": {"mangas": […], "has_next_page": true}}
← {"id": 8, "error": {"kind": "network", "message": "the site did not answer in time"}}
```

`{"id": 0, "method": "cancel", "params": {"id": 7}}` drops a call the server stopped waiting for.

Every source call names its extension (`ext`: the jar and class `install` returned) and source id: the sidecar keeps no
list of its own, the server's database is the one list of what is installed.

| method | params | result |
|---|---|---|
| `hello` | | `{protocol, lib_min, lib_max}` |
| `memory` | | `{heap_used, heap_max, loaded_jars}` |
| `install` | `file`: a downloaded `.jar` (preferred; the Keiyoushi repo publishes these) or `.apk` (converted with dex2jar) | `ExtensionInfo`: `pkg, name, version_name, version_code, lib_version, nsfw, class, jar, sources[]` |
| `uninstall` | `jar` | |
| `sources` | `ext` | `[SourceInfo]`: `id, name, lang, base_url, supports_latest, configurable` |
| `popular`, `latest` | `ext, source, page` | `{mangas: [Manga], has_next_page}` |
| `search` | `ext, source, page, query, filters?` | same |
| `filters` | `ext, source` | the source's filter list (below) |
| `preferences` | `ext, source` | the source's own settings, as it lists them: `{type, key, title, summary, enabled, visible, default, value, …}` with `type` one of `checkbox`, `switch`, `list`, `multi` (both with `entries, entry_values`), `text` |
| `set_preference` | `ext, source, index, value` | the same list, after the change (a source may turn a value down) |
| `update` | `ext, source, manga, details? (true), chapters? (true)` | `{manga: Manga, chapters: [Chapter]}`, one call: lib 1.6 sources refuse two updates of one series at once |
| `pages` | `ext, source, chapter` | `[{index, url, image_url}]` |
| `image` | `ext, source, page` | `{path, mime, size}`: a temp file the server streams and deletes |
| `thumbnail` | `ext, source, url` | same, for a cover: a plain GET with the source's client and headers |
| `js` | `script` | `{class, value}`: runs the script through `QuickJs` as an extension would (diagnostics and tests) |

`Manga` is `{url, title, artist, author, description, genre, status, thumbnail_url, initialized, memo?}`; `Chapter` is
`{url, name, date_upload (ms), chapter_number (-1 when unknown), scanlator, memo?}`. `memo` is extension-lib 1.6's
per-item scratch object: keep it and send it back.

**Filters** come out as the source builds them: `{type, name, state, values?}` with `type` one of `header`,
`separator`, `select` (state = index), `text`, `checkbox`, `tristate` (0 ignore, 1 include, 2 exclude), `group` (state
= its children), `sort` (state = `{index, ascending}` or null). They go back into `search` as changes by position:
`[{"index": 2, "state": [{"index": 0, "state": 1}]}]`, applied to a fresh list.

**Error kinds**: `extension` (bad or unsupported extension), `http` (`HTTP 404`…), `network`, `cloudflare`,
`webview` (the extension needs a browser), `unsupported` (the source does not do that), `internal`; the server adds
`timeout` and `bridge`.

## Calls from the sidecar

The sidecar can ask the server too, on the same pipes: a line with `call` on its stdout, the answer on its stdin.

```
← {"call": 3, "method": "js.eval", "params": {"context": 1, "script": "…"}}
→ {"answer": 3, "result": {"value": 42}}
→ {"answer": 4, "error": {"kind": "script", "message": "nope is not defined"}}
```

Only `js.*` exists. A few extensions unpack obfuscated page lists with `app.cash.quickjs.QuickJs`, the QuickJS engine
Mihon ships on Android. Bundling a JavaScript engine for the JVM only for them meant GraalJS, about 80 MB of jars.
Instead, the sidecar's `QuickJs` is a stub that sends the script to the server, which runs it in real QuickJS
(`rquickjs`, `crates/tankobon-bridge/src/js.rs`).

| method | params | result |
|---|---|---|
| `js.create` | | `{context}`: one per `QuickJs` object; its globals persist between scripts, as on Android |
| `js.eval` | `context, script` | `{value}`: a boolean, number, string, or array of those; anything else is `null` |
| `js.close` | `context` | |

Scripts run as non-strict global code, as on Android, because packed scripts rely on that. Each script has 10 s; all
contexts together have 64 MB, and at most 64 contexts can be open at once. When the sidecar exits, its contexts are
dropped. `QuickJs.set`, which exposes a Java object to a script, can't cross between processes, so it throws.

## Tried and not kept: fetching images without it

The idea was for the server to fetch covers and chapter pages in Rust, so that reading and downloading wouldn't need
the JVM, whenever a source's HTTP client adds nothing beyond a plain GET with its headers. In a sample of 15 Keiyoushi
extensions (MangaDex, MangaPill, WeebCentral, Asura and 11 others), every one adds Keiyoushi's own minified
interceptors (`keiyoushi.a.j`, `.p`, `.k`, …). There is no telling from outside whether these change a request, so no
source qualified, and the code was removed. Images keep going through the sidecar, which already runs while chapters
are read or downloaded.
