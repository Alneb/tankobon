# HTTP API

tankobon's own API, which its web UI uses. JSON in and out; times are seconds since 1970. It may still change between versions.
Apps made for Suwayomi use [its API](#suwayomis-api) instead. Who may ask for what: [Signing in](AUTH.md).

| route | answer |
|---|---|
| `GET /health` | `ok` |
| `GET /api/about` | `{name, version, schema, library}` |
| `GET /api/library` | `{series: [{id, title, source (a string: source ids are 64-bit; `"0"` is the library folder), chapters, unread, new, last_read_at, latest_at, added_at, downloaded, bookmarks, started, status, categories, next_chapter}]}`; `categories` empty means the Default tab; `next_chapter` is what "continue reading" opens |
| `POST /api/library/scan` | reads the library folder again: `{series, new_series, new_chapters, missing_chapters}` |
| `GET /api/updates?limit=` | `{chapters: [{chapter_id, chapter, number, series_id, series, at, read, last_page, page_count}], unseen}`, newest arrival first; only chapters that arrived after their series was added. `unseen`: unread ones that arrived since Updates was last looked at (the badge) |
| `POST /api/updates/seen` | Updates was looked at: `unseen` counts from now |
| `GET /api/library/update` | `{running, last, settings, next_run, seen_at}`: the running update's progress (`{trigger, category, started_at, total, done, new_chapters, errors, current: [titles], cancelling}`) or null; the last update's report (`{trigger, started_at, finished_at, checked, total, new_chapters, queued, cancelled, found: [{series_id, title, new_chapters, queued}], skipped: [{series_id, title, reason, until}], errors: [{series_id, title, source, source_name, error}]}`); `reason` is `completed`, `unread`, `not_started` or `not_expected` (then `until` is when its next chapter is due) |
| `POST /api/library/update` | `{category?}` → 202 `{running}`: updates the library now (scans the folder, then asks the sources of its online series), or one category's series; 409 when one is running |
| `DELETE /api/library/update` | stops the running update after the series being asked about; 404 when none runs |
| `PUT /api/library/update/settings` | the settings (below), answered brought into range |
| `GET /api/history?limit=` | the same shape: the last chapter read in each series, newest first; `read_seconds` is the series' reading time and `resume` the chapter to open (this one if unfinished, else the next unread) |
| `DELETE /api/history/{series}` | takes a series out of History (read marks and reading time stay) |
| `DELETE /api/history` | clears History |
| `GET /api/series/{id}` | `{series: {…}, source, chapters: [{id, url, name, number, number_label, volume, scanlator, uploaded_at, fetched_at, downloaded, page_count, read, bookmarked, last_page, last_read_at}]}` in reading order; `number` is recognised from the whole list (Mihon's rules), `number_label` is how to show it ("2a"); `source` is `{name, lang, base_url}` for an online series whose extension is installed, else null |
| `PUT /api/series/{id}/library` | `{on}`: put an online series in the library or take it out (chapters and where you were are kept); a library-folder series cannot be taken out (422) |
| `POST /api/series/{id}/migrate` | `{source, manga, chapters?=true, categories?=true, copy?=false, remove_downloads?=false}` → `{series_id, read, bookmarked, kept_old, deleted}`. Moves a library series to `manga` on `source` (asked fresh first; 422 if it lists no chapters): chapters numbered up to the highest read become read, bookmarks/place/reading time carry by number, categories and reader/list/auto-download choices carry, chapters you already had stay out of Updates. A move takes the old one out of the library (keeping its date added; `remove_downloads` deletes its files); a copy keeps both. A library-folder series is always copied |
| `POST /api/series/{id}/refresh` | asks an online series' source again → `{series_id, new_chapters, removed_chapters, reuploads, no_chapters, queued}` (`queued`: new chapters that download on their own); for a library-folder series, scans the folder |
| `PUT /api/series/{id}/auto-download` | `{on}`: `true` always downloads its new chapters, `false` never, `null` as its categories say (`series.auto_download`) |
| `PUT /api/series/{id}/interval` | `{days}`: check it every 1–28 days, or `null` to measure from its releases (`series.fetch_interval`, `interval_set`, `next_update`) |
| `GET /api/series/{id}/cover?w=` | the cover (`cover.*` in the folder, else the first page of chapter 1; an online series' through its source, sharing Browse's cache) as a JPEG thumbnail `w` pixels wide (64–1200, default 480), cached; GIF covers, and AVIF ones where `avifdec` is not installed, are sent as they are |
| `PUT /api/series/{id}/reader` | the reader's options for this series, any small JSON object |
| `PUT /api/series/{id}/chapter-view` | how this series' chapter list is filtered and sorted, a small JSON object the web UI owns (returned as `series.chapter_view`) |
| `GET /api/chapters/{id}/pages` | `{series, count, pages: [names]}`; a chapter not on disk is read online: `{series, count, online: true}` (the page list is remembered 30 minutes) |
| `GET /api/chapters/{id}/pages/{n}?w=&crop=1&as=grey` | page `n` (0-based); see below. `as=grey` sends a JPEG XL page as a PNG in greys, for e-ink readers. `crop=1` cuts plain margins (decoded on the server, sent as JPEG, cached; a page with nothing to cut goes out as usual). Online pages come through the source once, then from a 512 MB disk cache |
| `PUT /api/chapters/{id}/progress` | `{page, finished, seconds?, incognito?}`: where you are; `finished` marks it read; `seconds` adds reading time (at most 600 a save); `incognito` keeps the page and read mark but leaves History alone |
| `POST /api/chapters/read` | `{ids, read}`: mark chapters read or unread (unread forgets the page) |
| `PUT /api/chapters/{id}/bookmark` | `{on}` |
| `PUT /api/chapters/{id}/notes/{page}` | `{at, strokes}` → `{kept}`: what is written on a page (0-based) now. `at`: when, in milliseconds since 1970; an older one than the server has is not kept. `strokes`: a list, empty for a wiped page; each is `{colour, width, points}`, the points x and y in turn, in ten-thousandths of the page's width and height, the width in those of its width, the colour as Android's ARGB number |
| `GET /api/notes?since=` | `{pages: [{seq, chapter_id, page, at, strokes, chapter, series_id, series}], latest}`: pages whose notes changed after `since` (a `seq`), at most 50, oldest change first; ask again with the last `seq` until none come |
| `POST /api/series/read` | `{series, read}`: mark every chapter of these series read or unread |
| `GET /api/categories` | `{categories: [{id, name, position, sort, count}]}` in tab order |
| `POST /api/categories` | `{name}` → 201 `{id}`; 422 when the name is empty or already used (case ignored) |
| `PATCH /api/categories/{id}` | `{name?, sort?}`; `sort: null` forgets the tab's own sort |
| `DELETE /api/categories/{id}` | its series stay in the library |
| `PUT /api/categories/order` | `{ids}`: the new tab order |
| `POST /api/series/categories` | `{series, add, remove}`: each series joins `add` and leaves `remove` |
| `GET /api/downloads` | `{paused, items: [{chapter_id, series_id, series_title, chapter_name, source, position, state, error, attempts, done, total}]}` in queue order; `state` is `queued`, `downloading` (with `done`/`total` pages) or `error` |
| `POST /api/downloads` | `{chapters?, series?, which?}` → `{queued}`: queues chapters of online series that are not downloaded (oldest first within a series), or a series' chapters (`which`: `unread`, the default, or `all`); a failed chapter is queued again |
| `DELETE /api/downloads` | `{chapters?}` → `{removed}`: takes chapters out of the queue (one that is downloading stops and its pages are thrown away); without `chapters`, every failed one |
| `POST /api/downloads/move` | `{chapter, top, series?}`: the chapter, or every queued chapter of its series, to the top or the bottom |
| `POST /api/downloads/pause` | `{paused}`: pausing stops what is downloading at once; its pages are kept and the next try resumes |
| `DELETE /api/downloads/files` | `{chapters}` → `{deleted}`: deletes downloaded chapters' files (they can still be read online) |
| `GET /api/events` | server-sent events: `queue` (the download list changed: fetch it again), `progress` (`{running: [{chapter_id, done, total}]}`), `update` (a library update's progress, as in `running` above) and `update-done` (`{new_chapters, queued}`). A client that falls behind gets `queue` and `update` with `{}`: fetch both again |
| `GET /api/extensions?refresh=` | `{bridge, repos: [{url, name, error}], installed: [{extension, update}], available: [{pkg, name, version_name, lib, nsfw, icon_url, langs, sources, repo}]}`; repository indexes are cached 6 h (`refresh=true` fetches now; offline, the last copy is used) |
| `GET`/`PUT /api/extensions/repos` | `{urls}`: repository `index.pb` addresses (https). Until a list is saved, `GET` gives the installation's defaults (`TANKOBON_EXTENSION_REPOS`); tankobon names none itself |
| `POST /api/extensions/{pkg}` | install or update from its repository (prebuilt jar when offered, else APK) → `{extension, version, sources}`; 503 when online sources are off |
| `DELETE /api/extensions/{pkg}` | uninstall (its sources go too) |
| `GET /api/extensions/{pkg}/icon` | its icon, fetched by the server from the address its repository gives and cached |
| `GET /api/sources` | `{bridge, sources: [{id, pkg, name, lang, base_url, supports_latest, configurable, pinned, last_used_at, nsfw}]}`; `id` is a **string** (64-bit) |
| `PUT /api/sources/{id}/pin` | `{on}` |
| `GET /api/sources/{id}/browse?kind=popular\|latest&page=` | `{mangas: [Manga], has_next_page, library: {url: series id}}` (shapes in [BRIDGE.md](BRIDGE.md#wire)); `library` marks results already in the library |
| `POST /api/sources/{id}/search` | `{query, page?, filters?, global?}` → same; `filters` are changes by position; `global: true` (a search across sources) leaves the source's "last used" alone |
| `GET /api/sources/{id}/filters` | the source's filter list |
| `POST /api/sources/{id}/series` | `{manga, fresh?}` → `{source, manga, chapters, library}` (`library`: its id when in the library): the series as its source has it, remembered for 15 minutes unless `fresh` (browse, search and filters are remembered too: `BRIDGE.md`) |
| `POST /api/sources/{id}/library` | `{manga, add?}` → `{series_id, new_chapters, …}`: keeps a browsed series and its chapters, in the library unless `add` is false (reading from Browse) |
| `GET /api/sources/{id}/thumb?url=&w=` | a browsed series' cover, fetched through the source, shrunk to JPEG and cached |
| `GET /api/shares?series=` | guest links (all, or one series'), newest first: `{shares: [{token, series_id, series_title, has_password, download, expires_at, created_at, visits, last_visit}], now}` |
| `POST /api/series/{id}/shares` | `{password?, download?=true, expires_in?}` (seconds, a minute to ten years; absent or null: never) → 201 and the share. The link is `/s/<token>/` |
| `PATCH /api/shares/{token}` | `{password?, download?, expires_in?}`: each one given changes; `password` `""`/null removes it (a new password ends every unlock); `expires_in: null` never expires |
| `DELETE /api/shares/{token}` | removes the link at once |
| `GET /api/chapters/{id}/file` | a chapter on disk as a file: the CBZ as it is, a folder chapter zipped as a CBZ |

Errors are `{error}` with a matching status. Any other `/api/…` path is a JSON 404; every other path is the web app.

## Downloads

Downloads run 5 sources at once, one chapter at a time per source. A page is tried 3 more times (2, 4, 8 s apart; the
first failure lists the pages again, as image addresses expire); a chapter whose page still fails is marked failed and
stays in the queue. Nothing starts with less than 200 MB free in the library. A page already read online is taken
from the cache, not fetched again.

Errors from a source come back as 502 with its message (`HTTP 503`, `the site did not answer in time`, …), 504 when it
takes too long, 501 when the source cannot do that.

## Library updates

Settings (`PUT /api/library/update/settings`, kept in the index): `interval_hours` (0 = never, else at least 6),
`include`/`exclude` (category ids, 0 = no category; exclude wins, an empty include list is every category),
`skip_completed`, `skip_unread`, `skip_not_started`, `smart` (skip a series until its next chapter is due),
`auto_download`, `download_include`/`download_exclude`, `download_new_only` (not a number already read under another
upload), `download_if_caught_up`, `download_limit` (per series per update, 0 = no limit),
`download_ahead` (once a quarter of a downloaded chapter is read, queue what is missing of the next N unread chapters;
0 = off, at most 20), `delete_after_read`
(null = never; 0 = the chapter just finished, N = the chapter N places before it, at most 5), `delete_on_mark_read`,
`delete_exclude` (categories never cleaned). Delete after read only removes downloads of online series that are
read and not bookmarked, a few minutes (5) after the series was last read; `POST /api/chapters/read` answers how
many downloads it `deleted`.

- A series' release interval is the median gap between its last 10 release days, 1 to 28 days (or set by hand). It is
  next checked one interval after its last release, and is still awaited until half an interval past that; every 4
  releases that do not come, the interval doubles (at most 28 days).
- The schedule counts from the start of the last full update, kept in the index, so restarts do not move it. A new
  index waits one interval before its first update.
- Up to 5 sources are asked at once, one series at a time per source, biggest sources first.
- New chapters download on their own only when they arrive in a series already in the library, oldest first.

## Pages and formats

A page is sent as it is stored when the request's `Accept` header names its format. AVIF, WebP, PNG, JPEG and GIF
are always sent as they are. A JXL page goes to a client that does not list `image/jxl` as a JPEG, decoded in the
server no wider than `w` pixels, and kept in a disk cache (`<data>/cache/pages`, 512 MB, oldest out first). At most
two pages decode at once. Responses carry `Vary: Accept`.

## Guest links (`/s/<token>/`)

A guest link opens one series to anyone who has it, without signing in. **The reverse proxy must let `/s/` through
without its login** (and nothing else): the app, its assets (`/s/assets/…`) and the guest API all live under it.
Guests read; they can change nothing.

| route | answer |
|---|---|
| `GET /s/<token>/api/share` | `{locked: true}` while a password is needed; else `{locked: false, series_id, title, download, expires_at}` (counts a visit) |
| `POST /s/<token>/api/unlock` | `{password}` → 204 with an unlock cookie for `/s/<token>/` (7 days, at most until the link expires); 403 wrong; 429 with `Retry-After` after 10 wrong passwords on a link (or 100 over all links) in 15 minutes |
| `GET /s/<token>/api/series/{id}` | the shared series in the owner's shape, minus anything private (addresses, categories, read state), with only the chapters **on disk** |
| `GET /s/<token>/api/series/{id}/cover` | the cover from the series' folder (never fetched through a source) |
| `GET /s/<token>/api/chapters/{id}/pages`, `…/pages/{n}` | as the owner's, for that series' chapters on disk |
| `GET /s/<token>/api/chapters/{id}/file` | the chapter's CBZ (403 when the link is for reading only) |
| `GET /s/<token>/api/download` | every chapter on disk as `<Series>.zip` (stored, streamed; 403 when reading only) |

An expired, removed or unknown link answers 404 everywhere. Passwords are kept as argon2id hashes; the unlock cookie
is an HMAC (key in `<data>/share-unlock.key`) over the token, the password hash and the time. A guest's reading stays
in their browser.

## Prepare

For full access only ([Prepare](PREPARE.md)). `path` is under the raw folder. 503 without `--raw`.

| Request | Answer |
|---|---|
| `GET /api/prepare` | `{ready, tools, cpus, jobs}`; a running job has `percent` and `phase`, a finished one `outcome` |
| `GET /api/prepare/folder?path=` | `{folders, archives, pages}` |
| `POST /api/prepare/scan` | `{path, options}` → `{scan, titles, there}`: volumes and chapters, known titles, chapters already in the library |
| `POST /api/prepare/plan` | `{path, options}` → what each kind of page gets |
| `POST /api/prepare/titles` | `{series, keys, every}` → `{found, titles, unanswered}` from the web; `every` asks all sources; `unanswered` names the sites that did not answer |
| `POST /api/prepare/titles/read` | `{text}` → titles in a pasted list or page |
| `POST /api/prepare/analysis` | `{path, refresh}` → `{pending}` or `{analysis}`: suggested starts of a volume. Ask again until it is there |
| `POST /api/prepare/contents` | `{path, id, signs}` → the contents page read |
| `GET /api/prepare/page?path=&id=&w=` | a page, no wider than `w`; from 1000 up, the page as it is when a browser can show it |
| `POST /api/prepare/jobs` | `{path, options}` → 201 `{id}` |
| `POST /api/prepare/jobs/{id}/pause`, `resume`, `restart` | 204, or 409 when it is in no state for that |
| `DELETE /api/prepare/jobs/{id}` | 204; finished chapters stay |
| `GET /api/prepare/jobs/{id}/log`, `/options` | the end of its log; what it was asked |

Events: `prepare` (progress), `prepare-jobs` (the queue changed).

## Suwayomi's API

For apps made for Suwayomi, such as Mihon with the Suwayomi extension (`crates/tankobon-server/src/suwayomi.rs`). It has every
type, field, argument and value of Suwayomi's own schema: a test holds the two against each other, and others ask what Mihon
asks, word for word.

- `POST /api/graphql`: queries and mutations, in JSON; with a file (a backup, an extension) as `multipart/form-data`.
- `GET /api/graphql`: subscriptions, over a WebSocket (`graphql-transport-ws` or `graphql-ws`). Refused to other sites' pages.
- `GET /api/v1/manga/{id}/thumbnail`, `/api/v1/manga/{id}/chapter/{sourceOrder}/page/{n}`, `/api/v1/chapter/{id}/download`,
  `/api/v1/backup/export/file`, `/api/v1/settings/about`.
- 64-bit numbers are text. Source 0 is the library folder, category 0 ("Default") is having none, `sourceOrder` counts from 1.
- A question may be 16 fields and 24 brackets deep.

A guest may look through the library and read. For them no chapter is read or bookmarked and no kept text is shown, also when a
filter asks for it. All else is refused, as is anything added later until it is put on the list (`MAY_ASK`).

What Suwayomi has and tankobon does not is answered, so that no app breaks on it, but does nothing:

- Trackers: there are none, and signing in to one is refused. Track in the app. Mihon's own tracker for Suwayomi, which brings
  back what was read, does work.
- Syncing with KOReader and SyncYomi: off.
- `login` and `refreshToken`: refused; whatever stands in front signs people in ([Signing in](AUTH.md)). Set the app to Basic.
- Updates of the server and the web UI: nothing new, ever; they are one program, updated by whoever installed it.
- Settings: library updates, automatic downloads and repositories are tankobon's own. The others show as off, and changing one
  is an error that names it.
