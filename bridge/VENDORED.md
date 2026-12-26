# Vendored code

The sidecar reuses Suwayomi-Server's Android compatibility layer and extension API, under the Mozilla Public License
2.0 (`LICENSE-MPL-2.0`). Those files keep their license; tankobon's own code (`src/main/kotlin/tankobon/`) is AGPL-3.0
like the rest of the repository.

Source: https://github.com/Suwayomi/Suwayomi-Server at `4081b05f02456ec099c85127dfa5253e968d48a7` (2026-11-22).

| here | upstream | changes |
|---|---|---|
| `src/main/java/` (android, androidx, xyz.nulldev, …) | `AndroidCompat/src/main/java`, `AndroidCompat/Config/src/main/java` | none |
| `src/main/resources/compat-reference.conf`, `font/` | `AndroidCompat/src/main/resources` | none |
| `src/main/kotlin/eu/kanade/tachiyomi/` | `server/src/main/kotlin/eu/kanade/tachiyomi` | `source/local` and `util/storage/EpubFile.kt` left out; `AppInfo` reports a fixed version and the image types tankobon shows |
| `src/main/kotlin/suwayomi/.../util/BytecodeEditor.kt`, `AndroidManifestParser.kt`, `util/lang/{RxCoroutineBridge,List,JsonObject}.kt` | same paths under `server/` | none |
| `src/main/kotlin/suwayomi/tachidesk/server/ServerConfig.kt`, `server/util/SocksUtils.kt`, `manga/impl/util/source/GetSource.kt` | — | small stand-ins with only what the vendored code calls |

KCEF (Chromium) is a compile-only dependency: the WebView classes compile, but nothing ships it, so an extension that
opens a WebView fails with the `webview` error instead of starting a browser.

`android-jar` (the Android API stubs) holds the classes that code does *not* implement, so the two must match. Upstream replaces
version 1.0.0 in place on its `android-jar` branch; `settings.gradle.kts` therefore names a commit of that branch, the last one
before the vendored code.

To update: copy the same paths from a newer commit, move `android-jar` to the commit of the same time, keep the stand-ins, rebuild (`./gradlew dist`), run the sidecar
check.

## Changes made after vendoring (2026-12-21)
- `app/cash/quickjs/QuickJs.java`: rewritten. Scripts run in QuickJS in the tankobon server (`tankobon.bridge.Host`,
  `crates/tankobon-bridge/src/js.rs`) instead of GraalJS, which was about 80 MB of jars. `set` is not supported.
- `xyz/nulldev/ts/config/ApplicationRootDir.kt`: no appdirs (and so no JNA); the folder is always passed in.
