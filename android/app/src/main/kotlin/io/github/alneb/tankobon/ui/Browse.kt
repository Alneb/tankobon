package io.github.alneb.tankobon.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.alneb.tankobon.Kept
import io.github.alneb.tankobon.Manga
import io.github.alneb.tankobon.MangaPage
import io.github.alneb.tankobon.Prefs
import io.github.alneb.tankobon.Refused
import io.github.alneb.tankobon.RemoteChapter
import io.github.alneb.tankobon.RemoteSeries
import io.github.alneb.tankobon.SeriesPage
import io.github.alneb.tankobon.SignedOut
import io.github.alneb.tankobon.Source
import io.github.alneb.tankobon.Sources
import io.github.alneb.tankobon.filterChanges
import io.github.alneb.tankobon.json
import io.github.alneb.tankobon.said
import java.io.IOException
import java.util.Locale
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.int
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

fun langName(code: String): String = when (code) {
  "all", "multi" -> "All languages"
  "", "other" -> "Other"
  else -> Locale.forLanguageTag(code).getDisplayName(Locale.ENGLISH).ifEmpty { code }
}

private fun Prefs.shownLangs(): Set<String> = langs ?: Locale.getDefault().let { setOf("all", "multi", "en", it.language, it.toLanguageTag()) }

@Composable
fun BrowseScreen(nav: Nav) {
  val app = app
  val answer = rememberAnswer("sources", kept = { app.net.kept<Sources>("/api/sources") }) { app.net.getKept<Sources>("/api/sources") }
  var query by rememberSaveable { mutableStateOf("") }
  var langs by rememberSaveable { mutableStateOf(false) }
  val list = rememberLazyListState()
  Column(Modifier.fillMaxSize()) {
    Bar("Browse") {
      PicButton(Pic.FILTER, "Languages") { langs = true }
      PicButton(Pic.DOWNLOAD, "Extensions") { nav.go(Spot.Extensions) }
    }
    Field(query, { query = it }, "Search every source", Modifier.fillMaxWidth().padding(12.dp), action = ImeAction.Search) {
      if (query.isNotBlank()) nav.go(Spot.Search(query.trim()))
    }
    Answered(answer) { a ->
      if (a.sources.isEmpty()) {
        Empty(if (a.bridge) "There are no sources yet." else "This server has no online sources.", "Extensions") { nav.go(Spot.Extensions) }
        return@Answered
      }
      val shown = remember(a, app.prefs.langs) { a.sources.filter { it.lang in app.prefs.shownLangs() || it.pinned } }
      if (shown.isEmpty()) {
        Empty("None of the ${many(a.sources.size, "source")} is in a language you chose.", "Choose languages") { langs = true }
      }
      val pinned = shown.filter { it.pinned }
      val last = shown.filter { it.lastUsedAt != null && !it.pinned }.sortedByDescending { it.lastUsedAt }.take(3)
      val rest = (shown - pinned.toSet()).groupBy { it.lang }.toSortedMap(compareBy({ it != "all" }, { langName(it) }))
      fun pin(s: Source) = app.scope.attempt(app) {
        app.net.put("/api/sources/${s.id}/pin") { put("on", !s.pinned) }
        answer.again()
      }
      Box(Modifier.weight(1f)) {
        LazyColumn(Modifier.fillMaxSize(), list, flingBehavior = calmFling()) {
          for ((title, some) in listOf("Pinned" to pinned, "Last used" to last)) {
            if (some.isNotEmpty()) item { Label(title) }
            items(some, { "$title ${it.id}" }) { SourceLine(nav, it, true) { pin(it) } }
          }
          for ((lang, some) in rest) {
            item { Label(langName(lang)) }
            items(some, { it.id }) { SourceLine(nav, it, false) { pin(it) } }
          }
        }
        Paging(list, Modifier.align(Alignment.BottomEnd)) { list.page(it) }
      }
      if (langs) {
        Sheet({ langs = false }, "Languages") {
          val on = app.prefs.shownLangs()
          val all = a.sources.groupingBy { it.lang }.eachCount().toSortedMap(compareBy({ it != "all" }, { langName(it) }))
          for ((lang, count) in all) Toggle(langName(lang), lang in on, many(count, "source")) { app.prefs.langs = if (it) on + lang else on - lang }
        }
      }
    }
  }
}

@Composable
private fun SourceLine(nav: Nav, s: Source, withLang: Boolean, pin: () -> Unit) = Line(
  s.name, listOfNotNull(langName(s.lang).takeIf { withLang }, s.baseUrl?.substringAfter("://")?.removePrefix("www.")).joinToString(" · "),
  Modifier.background(colours.panel), onClick = { nav.go(Spot.Source(s.id, s.name, s.supportsLatest)) },
) { PicButton(Pic.BOOKMARK, if (s.pinned) "Unpin" else "Pin", colour = if (s.pinned) colours.accent else colours.faint, onClick = pin) }

/** The answers of a source, page after page as the person gets to their end. */
@Composable
private fun rememberMangas(vararg keys: Any?, ask: suspend (Int) -> MangaPage): Mangas {
  val m = remember(*keys) { Mangas() }
  LaunchedEffect(m, m.wanted) {
    if (m.wanted <= m.page) return@LaunchedEffect
    m.error = null
    m.loading = true
    try {
      val r = ask(m.page + 1)
      val known = m.all.mapTo(HashSet()) { it.url }
      m.all += r.mangas.filter { known.add(it.url) }
      m.library += r.library
      m.page++
      m.more = r.hasNextPage
    } catch (e: IOException) {
      m.error = e.said()
    } catch (e: Refused) {
      m.error = e.said()
    } catch (e: SignedOut) {
      m.error = e.said()
    } catch (e: IllegalArgumentException) {
      m.error = e.said()
    }
    m.loading = false
    if (m.error != null) m.wanted = m.page
  }
  return m
}

private class Mangas {
  val all = mutableStateListOf<Manga>()
  var library by mutableStateOf(emptyMap<String, Long>())
  var page by mutableIntStateOf(0)
  var wanted by mutableIntStateOf(1)
  var more by mutableStateOf(true)
  var loading by mutableStateOf(true)
  var error by mutableStateOf<String?>(null)

  fun next() {
    if (more && !loading) wanted = page + 1
  }
}

@Composable
fun SourceScreen(nav: Nav, spot: Spot.Source) {
  val app = app
  val scope = rememberCoroutineScope()
  val focus = LocalFocusManager.current
  var kind by rememberSaveable { mutableStateOf("popular") }
  var typed by rememberSaveable { mutableStateOf("") }
  var query by rememberSaveable { mutableStateOf("") }
  // As text: what is changed should outlive a visit to a series.
  var was by rememberSaveable { mutableStateOf<String?>(null) }
  var now by rememberSaveable { mutableStateOf<String?>(null) }
  var used by rememberSaveable { mutableStateOf<String?>(null) }
  var filtering by rememberSaveable { mutableStateOf(false) }
  fun list(t: String?) = t?.let { json.parseToJsonElement(it) as JsonArray }

  val mangas = rememberMangas(spot.id, kind, query, used) { page ->
    if (kind == "search") {
      json.decodeFromString(
        app.net.post("/api/sources/${spot.id}/search") {
          put("query", query)
          put("page", page)
          used?.let { put("filters", filterChanges(list(was)!!, list(it)!!)) }
        },
      )
    } else {
      app.net.get("/api/sources/${spot.id}/browse?kind=$kind&page=$page")
    }
  }
  fun search() {
    focus.clearFocus()
    query = typed.trim()
    kind = if (query.isEmpty() && used == null) "popular" else "search"
  }
  Column(Modifier.fillMaxSize()) {
    Bar(spot.name, nav::back) {
      PicButton(Pic.FILTER, "Filters", on = used != null) {
        if (now != null) filtering = true else scope.attempt(app) {
          was = app.net.text("/api/sources/${spot.id}/filters")
          now = was
          filtering = true
        }
      }
    }
    Row(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
      Field(typed, { typed = it }, "Search ${spot.name}", Modifier.weight(1f), action = ImeAction.Search, done = ::search)
    }
    Row {
      Tab("Popular", kind == "popular") { kind = "popular" }
      if (spot.latest) Tab("Latest", kind == "latest") { kind = "latest" }
      if (query.isNotEmpty() || used != null) Tab("Search", kind == "search") { kind = "search" }
    }
    Rule()
    MangaGrid(nav, spot.id, mangas)
  }
  if (filtering) {
    Sheet({ filtering = false }, "Filters") {
      Row(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp)) {
        Push("Search", Modifier.weight(1f), main = true) { filtering = false; used = now.takeIf { it != was }; kind = "search"; search() }
        Push("Reset", Modifier.weight(1f)) { now = was; used = null }
      }
      list(now)?.let { all -> if (all.isEmpty()) Empty("This source has no filters.") else Filters(all) { now = it.toString() } }
    }
  }
}

@Composable
private fun MangaGrid(nav: Nav, source: String, m: Mangas) {
  val grid = rememberLazyGridState()
  Box(Modifier.fillMaxSize()) {
    LazyVerticalGrid(
      GridCells.Adaptive(app.prefs.library.size.dp), Modifier.fillMaxSize(), grid, PaddingValues(12.dp),
      verticalArrangement = Arrangement.spacedBy(14.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), flingBehavior = calmFling(),
    ) {
      itemsIndexed(m.all, { _, manga -> manga.url }) { i, manga ->
        if (i >= m.all.size - 8) LaunchedEffect(m.page) { m.next() }
        MangaCard(source, manga, m.library[manga.url] != null, Modifier.fillMaxWidth()) {
          val known = m.library[manga.url]
          if (known != null) nav.go(Spot.Series(known)) else nav.go(Spot.Remote(source, manga))
        }
      }
      item(span = { GridItemSpan(maxLineSpan) }) {
        when {
          m.error != null -> Empty(m.error.orEmpty(), "Try again") { m.wanted = m.page + 1 }
          m.loading -> Waiting(Modifier.fillMaxWidth().padding(32.dp))
          m.all.isEmpty() -> Empty("Nothing found.")
        }
      }
    }
    Paging(grid, Modifier.align(Alignment.BottomEnd).navigationBarsPadding()) { grid.page(it) }
  }
}

@Composable
private fun MangaCard(source: String, m: Manga, have: Boolean, modifier: Modifier, tap: () -> Unit) = Column(modifier.clickable(onClick = tap)) {
  Box {
    val url = thumbUrl(source, m.thumbnailUrl)
    if (url != null) Cover(url, null, Modifier.fillMaxWidth().aspectRatio(2f / 3f)) else Box(Modifier.fillMaxWidth().aspectRatio(2f / 3f).background(colours.soft))
    if (have) Small("In library", Modifier.padding(5.dp).background(colours.accent).padding(horizontal = 5.dp), colours.onAccent)
  }
  Text(m.title, Modifier.padding(top = 6.dp).height(36.dp), color = colours.ink, fontSize = 13.sp, lineHeight = 18.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
}

/** A source's own filters, as it sends them (docs/BRIDGE.md). */
@Composable
private fun Filters(all: JsonArray, set: (JsonArray) -> Unit) {
  fun put(i: Int, state: JsonElement) = set(JsonArray(all.mapIndexed { j, f -> if (i == j) JsonObject(f.jsonObject + ("state" to state)) else f }))
  all.forEachIndexed { i, one ->
    val f = one.jsonObject
    val name = f["name"]?.jsonPrimitive?.content.orEmpty()
    val state = f["state"]
    val values = (f["values"] as? JsonArray)?.map { it.jsonPrimitive.content }.orEmpty()
    when (f["type"]?.jsonPrimitive?.content) {
      "header" -> Label(name)
      "separator" -> Rule()
      "text" -> Field(state?.jsonPrimitive?.content.orEmpty(), { put(i, JsonPrimitive(it)) }, name, Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp))
      "checkbox" -> (state?.jsonPrimitive?.booleanOrNull == true).let { on -> Toggle(name, on) { put(i, JsonPrimitive(it)) } }
      "tristate" -> (state?.jsonPrimitive?.intOrNull ?: 0).let { now ->
        Line(name, onClick = { put(i, JsonPrimitive((now + 1) % 3)) }) {
          Text(listOf("", "with", "without")[now], color = if (now == 2) colours.bad else colours.accent, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
        }
      }
      "select" -> Folded(name, values.getOrNull(state?.jsonPrimitive?.intOrNull ?: 0)) {
        values.forEachIndexed { v, says -> Line(says, onClick = { put(i, JsonPrimitive(v)) }) { if (v == state?.jsonPrimitive?.intOrNull) Icon(Pic.CHECK, "Chosen") } }
      }
      "sort" -> {
        val now = state as? JsonObject
        val at = now?.get("index")?.jsonPrimitive?.int
        val up = now?.get("ascending")?.jsonPrimitive?.boolean == true
        Folded(name, at?.let { values.getOrNull(it) }) {
          values.forEachIndexed { v, says ->
            Line(says, onClick = { put(i, JsonObject(mapOf("index" to JsonPrimitive(v), "ascending" to JsonPrimitive(v == at && !up)))) }) {
              if (v == at) Icon(if (up) Pic.UP else Pic.DOWN, if (up) "Ascending" else "Descending")
            }
          }
        }
      }
      "group" -> {
        val inside = state as? JsonArray ?: JsonArray(emptyList())
        val on = inside.count { c -> c.jsonObject["state"].let { it is JsonPrimitive && it !is JsonNull && it.content !in setOf("0", "false", "") } }
        Folded(name, if (on > 0) "$on set" else null) { Filters(inside) { put(i, it) } }
      }
    }
  }
}

@Composable
private fun Folded(name: String, now: String?, content: @Composable () -> Unit) {
  var open by rememberSaveable(name) { mutableStateOf(false) }
  Line(name, now, onClick = { open = !open }) { Icon(if (open) Pic.UP else Pic.DOWN, null, colour = colours.muted) }
  if (open) Column(Modifier.padding(start = 12.dp)) { content() }
}

/** A search in every source at once; with `move`, for where to move a series. */
@Composable
fun SearchScreen(nav: Nav, spot: Spot.Search) {
  val app = app
  val focus = LocalFocusManager.current
  var typed by rememberSaveable { mutableStateOf(spot.query) }
  var query by rememberSaveable { mutableStateOf(spot.query) }
  val sources = rememberAnswer("sources") { app.net.get<Sources>("/api/sources") }
  val found = remember(query) { mutableStateMapOf<String, Any>() }
  val shown = remember(sources.value, app.prefs.langs) {
    sources.value?.sources.orEmpty().filter { it.lang in app.prefs.shownLangs() || it.pinned }.sortedWith(compareBy({ !it.pinned }, { -(it.lastUsedAt ?: 0L) }, { it.name }))
  }
  LaunchedEffect(query, shown) {
    if (query.isBlank()) return@LaunchedEffect
    val few = Semaphore(5)
    coroutineScope {
      for (s in shown) {
        if (s.id in found) continue
        async {
          few.withPermit {
            found[s.id] = try {
              json.decodeFromString<MangaPage>(app.net.post("/api/sources/${s.id}/search") { put("query", query); put("page", 1); put("global", true) })
            } catch (e: IOException) {
              e.said()
            } catch (e: Refused) {
              e.said()
            } catch (e: SignedOut) {
              e.said()
            } catch (e: IllegalArgumentException) {
              e.said()
            }
          }
        }
      }
    }
  }
  val list = rememberLazyListState()
  Column(Modifier.fillMaxSize()) {
    Bar(if (spot.move != null) "Move to…" else "Search", nav::back)
    Field(typed, { typed = it }, "Search every source", Modifier.fillMaxWidth().padding(12.dp), action = ImeAction.Search) {
      focus.clearFocus()
      query = typed.trim()
    }
    Answered(sources) {
      // Those with something first.
      val order = shown.sortedBy { s -> (found[s.id] as? MangaPage)?.let { if (it.mangas.isEmpty()) 2 else 0 } ?: 1 }
      Box(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize(), list, flingBehavior = calmFling()) {
          items(order, { it.id }) { s ->
            val r = found[s.id]
            Line(s.name, listOfNotNull(langName(s.lang), if (r == null) "looking…" else if (r is String) r else null, "nothing".takeIf { (r as? MangaPage)?.mangas?.isEmpty() == true }).joinToString(" · "),
              onClick = { nav.go(Spot.Source(s.id, s.name, s.supportsLatest)) })
            if (r is MangaPage && r.mangas.isNotEmpty()) {
              LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp), flingBehavior = calmFling()) {
                items(r.mangas, { it.url }) { m ->
                  MangaCard(s.id, m, r.library[m.url] != null, Modifier.width(100.dp)) {
                    val known = r.library[m.url]
                    if (known != null && spot.move == null) nav.go(Spot.Series(known)) else nav.go(Spot.Remote(s.id, m, spot.move))
                  }
                }
              }
            }
          }
        }
        Paging(list, Modifier.align(Alignment.BottomEnd).navigationBarsPadding()) { list.page(it) }
      }
    }
  }
}

private val STATUS = listOf(null, "Ongoing", "Completed", "Licensed", "Publishing finished", "Cancelled", "On hiatus")

/** A series as its source has it, not in the library yet. */
@Composable
fun RemoteScreen(nav: Nav, spot: Spot.Remote) {
  val app = app
  val scope = rememberCoroutineScope()
  var busy by remember { mutableStateOf(false) }
  var moving by rememberSaveable { mutableStateOf(false) }
  var newest by rememberSaveable { mutableStateOf(true) }
  val answer = rememberAnswer(spot) {
    json.decodeFromString<RemoteSeries>(app.net.post("/api/sources/${spot.source}/series") { put("manga", json.encodeToJsonElement(Manga.serializer(), spot.manga)) })
  }
  val manga = answer.value?.let { spot.manga.with(it.manga) } ?: spot.manga
  val list = rememberLazyListState()

  suspend fun keep(add: Boolean): Long = json.decodeFromString<Kept>(
    app.net.post("/api/sources/${spot.source}/library") { put("manga", json.encodeToJsonElement(Manga.serializer(), manga)); put("add", add) },
  ).seriesId
  fun does(what: suspend () -> Unit) {
    if (busy) return
    busy = true
    scope.attempt(app, what).invokeOnCompletion { busy = false }
  }
  /** Read without adding it: the server keeps the series apart from the library, and the reader opens. */
  fun read(c: RemoteChapter) = does {
    val id = keep(false)
    val page = app.net.getKept<SeriesPage>("/api/series/$id")
    nav.go(page.chapters.find { it.url == c.url }?.let { Spot.Read(id, it.id) } ?: Spot.Series(id))
  }

  Column(Modifier.fillMaxSize()) {
    Bar(manga.title, nav::back, answer.value?.source?.name)
    Box(Modifier.fillMaxSize()) {
      LazyColumn(Modifier.fillMaxSize(), list, flingBehavior = calmFling()) {
        item {
          Row(Modifier.padding(16.dp), Arrangement.spacedBy(16.dp)) {
            thumbUrl(spot.source, manga.thumbnailUrl)?.let { Cover(it, null, Modifier.size(112.dp, 168.dp)) }
            Column(Modifier.weight(1f), Arrangement.spacedBy(6.dp)) {
              Text(manga.title, color = colours.ink, fontSize = 20.sp, lineHeight = 26.sp, fontWeight = FontWeight.SemiBold)
              Small(listOfNotNull(manga.author, manga.artist).filter { it.isNotBlank() }.distinct().joinToString(" · "), lines = 2)
              Small(STATUS.getOrNull(manga.status).orEmpty())
              val known = answer.value?.library
              when {
                spot.move != null -> Push("Move here", main = true, enabled = !busy && answer.value != null, pic = Pic.MIGRATE) { moving = true }
                known != null -> Push("Open in the library", main = true, pic = Pic.LIBRARY) { nav.go(Spot.Series(known)) }
                else -> Push(if (busy) "One moment…" else "Add to the library", main = true, enabled = !busy, pic = Pic.LIBRARY) {
                  does {
                    val id = keep(true)
                    app.changes.value++
                    nav.swap(Spot.Series(id))
                  }
                }
              }
            }
          }
          About(manga.description, manga.genre.orEmpty().split(',').map { it.trim() }.filter { it.isNotEmpty() })
        }
        val chapters = answer.value?.chapters
        if (chapters == null) {
          item { if (answer.error != null) Empty(answer.error.orEmpty(), "Try again") { answer.again() } else Waiting(Modifier.fillMaxWidth().padding(32.dp)) }
        } else {
          item {
            Row(Modifier.padding(end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
              Label(many(chapters.size, "chapter"), Modifier.weight(1f).padding(start = 16.dp))
              PicButton(Pic.SORT, if (newest) "First chapter first" else "Newest first") { newest = !newest }
            }
          }
          items(if (newest) chapters else chapters.reversed(), { it.url }) { c ->
            Line(c.name, listOfNotNull(moment(c.dateUpload / 1000).takeIf { it.isNotEmpty() }, c.scanlator?.takeIf { it.isNotBlank() }).joinToString(" · "), Modifier.background(colours.panel), onClick = if (spot.move == null) { { read(c) } } else null)
          }
        }
      }
      Paging(list, Modifier.align(Alignment.BottomEnd).navigationBarsPadding()) { list.page(it) }
    }
  }
  if (moving && spot.move != null) {
    var chapters by rememberSaveable { mutableStateOf(true) }
    var categories by rememberSaveable { mutableStateOf(true) }
    var copy by rememberSaveable { mutableStateOf(false) }
    var downloads by rememberSaveable { mutableStateOf(false) }
    Sheet({ moving = false }, "Move here") {
      Toggle("What you read", chapters, "By chapter number") { chapters = it }
      Toggle("Categories", categories) { categories = it }
      Toggle("Keep the old one too", copy) { copy = it }
      if (!copy) Toggle("Delete its downloads on the server", downloads) { downloads = it }
      Push(if (copy) "Copy" else "Move", Modifier.fillMaxWidth().padding(16.dp), main = true, enabled = !busy) {
        moving = false
        does {
          val id = json.decodeFromString<Kept>(
            app.net.post("/api/series/${spot.move}/migrate") {
              put("source", spot.source)
              put("manga", json.encodeToJsonElement(Manga.serializer(), manga))
              put("chapters", chapters)
              put("categories", categories)
              put("copy", copy)
              put("remove_downloads", downloads && !copy)
            },
          ).seriesId
          app.changes.value++
          nav.home(Home.LIBRARY)
          nav.go(Spot.Series(id))
        }
      }
    }
  }
}
