package io.github.alneb.tankobon.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.alneb.tankobon.Categories
import io.github.alneb.tankobon.Category
import io.github.alneb.tankobon.Eink
import io.github.alneb.tankobon.Library
import io.github.alneb.tankobon.LibrarySeries
import io.github.alneb.tankobon.LibraryView
import io.github.alneb.tankobon.SeriesPage
import io.github.alneb.tankobon.now
import io.github.alneb.tankobon.shown
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.put

fun ids(all: Collection<Long>) = JsonArray(all.map { JsonPrimitive(it) })

/** Moves a grid by most of a screen, at once. */
suspend fun LazyGridState.page(way: Int) {
  scroll { scrollBy(way * layoutInfo.viewportSize.height * 0.85f) }
}

private val SORTS = listOf("title" to "Title", "read" to "Last read", "latest" to "Latest chapter", "added" to "Added", "unread" to "Unread", "chapters" to "Chapters")

@Composable
fun LibraryScreen(nav: Nav) {
  val app = app
  val scope = rememberCoroutineScope()
  val library = rememberAnswer("library", kept = { app.net.kept<Library>("/api/library") }) { app.net.getKept<Library>("/api/library") }
  val categories = rememberAnswer("categories", kept = { app.net.kept<Categories>("/api/categories") }) { app.net.getKept<Categories>("/api/categories") }
  val offline by app.net.offline.collectAsStateWithLifecycle()
  val held by app.offline.here.collectAsStateWithLifecycle()
  val here = remember(held) { held.values.mapTo(HashSet()) { it.series } }
  val view = app.prefs.library
  var tab by rememberSaveable { mutableStateOf(0) }
  var query by rememberSaveable { mutableStateOf<String?>(null) }
  var options by rememberSaveable { mutableStateOf(false) }
  var more by rememberSaveable { mutableStateOf(false) }
  var picked by rememberSaveable { mutableStateOf(emptyList<Long>()) }
  val grid = rememberLazyGridState()

  LaunchedEffect(library.value) {
    // A cover its source changed shows within a week.
    val week = (now() / (7 * 86_400)).toInt()
    if (!offline && app.prefs.covers < week) app.prefs.covers = week
  }
  BackCloses(query != null) { query = null }
  BackCloses(picked.isNotEmpty()) { picked = emptyList() }

  Column(Modifier.fillMaxSize()) {
    if (picked.isNotEmpty()) {
      PickedBar(picked, library.value?.series.orEmpty(), categories.value?.categories.orEmpty()) { picked = emptyList() }
    } else {
      Bar("Library", under = if (offline) "Offline: as last seen" else null) {
        if (query == null) PicButton(Pic.SEARCH, "Search") { query = "" }
        PicButton(Pic.FILTER, "Show and sort", on = view.unread != 0 || view.downloaded != 0 || view.started != 0 || view.completed != 0) { options = true }
        PicButton(Pic.MORE, "Menu") { more = true }
      }
    }
    query?.let { q ->
      Row(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
        Field(q, { query = it }, "Search your library", Modifier.weight(1f), action = ImeAction.Search)
        PicButton(Pic.CLOSE, "Close the search") { query = null }
      }
    }
    Answered(library) { all ->
      // Like the web's: every series, each category, and what is in none when something is.
      val tabs = buildList {
        add(null)
        categories.value?.categories?.filterTo(this) { it.count > 0 }
        if (size > 1 && all.series.any { it.categories.isEmpty() }) add(Category(0, "No category"))
      }
      val on = tabs.getOrNull(tab)
      val shown = remember(all, view, on, query, here) { all.series.shown(view, on?.id, query.orEmpty(), here, on?.sort?.takeIf { s -> SORTS.any { it.first == s } }) }
      if (tabs.size > 1 && query.isNullOrBlank()) {
        Row(Modifier.fillMaxWidth().background(colours.panel).horizontalScroll(rememberScrollState())) {
          tabs.forEachIndexed { i, c ->
            Tab(c?.name ?: "All", i == tab, if (c == null) all.series.size else c.count.takeIf { it > 0 }) { tab = i }
          }
        }
        Rule()
      }
      val content: @Composable () -> Unit = {
        Box(Modifier.fillMaxSize()) {
          val list = view.show == "list"
          LazyVerticalGrid(
            if (list) GridCells.Fixed(1) else GridCells.Adaptive(view.size.dp), Modifier.fillMaxSize(), grid,
            if (list) PaddingValues(vertical = 4.dp) else PaddingValues(12.dp),
            verticalArrangement = Arrangement.spacedBy(if (list) 0.dp else 14.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), flingBehavior = calmFling(),
          ) {
            if (shown.isEmpty()) {
              item(span = { GridItemSpan(maxLineSpan) }) {
                Empty(if (all.series.isEmpty()) "Your library is empty. Browse has series to add." else "Nothing here with these filters.")
              }
            }
            items(shown, { it.id }) { s ->
              val tap = { if (picked.isEmpty()) nav.go(Spot.Series(s.id)) else picked = if (s.id in picked) picked - s.id else picked + s.id }
              val hold = { if (!app.prefs.guest && s.id !in picked) picked = picked + s.id }
              if (list) SeriesLine(s, s.id in picked, s.id in here, hold, tap) else SeriesCard(s, view, s.id in picked, s.id in here, hold, tap)
            }
          }
          Paging(grid, Modifier.align(Alignment.BottomEnd)) { grid.page(it) }
        }
      }
      if (Eink.on) content() else PullToRefreshBox(library.loading && library.value != null, { library.again(); categories.again() }) { content() }
    }
  }

  if (options) ViewSheet(view, { app.prefs.library = it }) { options = false }
  if (more) {
    Sheet({ more = false }) {
      if (!app.prefs.guest) {
        Line("Look for new chapters", "The server asks every source; it can take some minutes", pic = Pic.UPDATES, onClick = {
          more = false
          scope.attempt(app) {
            app.net.post("/api/library/update")
            app.said.value = "Your server is looking for new chapters."
          }
        })
      }
      Line("Reload", pic = Pic.REFRESH, onClick = { more = false; library.again(); categories.again() })
      Line("Open one at random", pic = Pic.BOOK, onClick = {
        more = false
        library.value?.series?.filter { it.unread > 0 }?.randomOrNull()?.let { nav.go(Spot.Series(it.id)) }
      })
      if (!app.prefs.guest) Line("Categories", pic = Pic.TAG, onClick = { more = false; nav.go(Spot.Categories) })
    }
  }
}

@Composable
private fun SeriesCard(s: LibrarySeries, view: LibraryView, picked: Boolean, here: Boolean, hold: () -> Unit, tap: () -> Unit) = Column(
  Modifier.combinedClickable(onLongClick = hold, onClick = tap)
    .then(if (picked) Modifier.border(3.dp, colours.accent, RoundedCornerShape(4.dp)) else Modifier),
) {
  Box {
    Cover(coverUrl(s.id, (view.size * 1.3f).dp), if (view.show == "covers") s.title else null, Modifier.fillMaxWidth().aspectRatio(2f / 3f))
    Row(Modifier.align(Alignment.TopStart).padding(5.dp), Arrangement.spacedBy(4.dp)) {
      if (s.unread > 0) Badge("${s.unread}")
      if (here) Box(Modifier.background(colours.panel, RoundedCornerShape(3.dp)).padding(3.dp)) { Icon(Pic.DOWNLOADED, "On this device", size = 14.dp) }
    }
  }
  if (view.show != "covers") {
    Text(
      s.title, Modifier.padding(top = 6.dp).height(36.dp), color = colours.ink, fontSize = 13.5.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium,
      maxLines = 2, overflow = TextOverflow.Ellipsis,
    )
  }
}

@Composable
private fun SeriesLine(s: LibrarySeries, picked: Boolean, here: Boolean, hold: () -> Unit, tap: () -> Unit) = Row(
  Modifier.fillMaxWidth().background(if (picked) colours.soft else colours.page).combinedClickable(onLongClick = hold, onClick = tap).padding(horizontal = 16.dp, vertical = 7.dp),
  Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
) {
  Cover(coverUrl(s.id, 60.dp), null, Modifier.size(42.dp, 60.dp))
  Column(Modifier.weight(1f)) {
    Text(s.title, color = colours.ink, fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    Small(listOfNotNull(many(s.chapters, "chapter"), "on this device".takeIf { here }, moment(s.lastReadAt).takeIf { it.isNotEmpty() }?.let { "read $it" }).joinToString(" · "))
  }
  if (picked) Icon(Pic.CHECK, "Picked") else if (s.unread > 0) Badge("${s.unread}")
}

@Composable
private fun Badge(says: String) = Text(
  says, Modifier.background(colours.accent, RoundedCornerShape(3.dp)).padding(horizontal = 6.dp, vertical = 1.dp),
  color = colours.onAccent, fontFamily = Mono, fontWeight = FontWeight.Medium, fontSize = 11.5.sp, lineHeight = 16.sp,
)

private val THREE = listOf(0 to "All", 1 to "Only", -1 to "Without")

@Composable
private fun ViewSheet(v: LibraryView, set: (LibraryView) -> Unit, close: () -> Unit) = Sheet(close, "Library") {
  Choice("Sort by", SORTS, v.sort) { set(if (it == v.sort) v.copy(desc = !v.desc) else v.copy(sort = it, desc = false)) }
  Toggle("The other way round", v.desc) { set(v.copy(desc = it)) }
  Choice("Unread", THREE, v.unread) { set(v.copy(unread = it)) }
  Choice("Downloaded, there or here", THREE, v.downloaded) { set(v.copy(downloaded = it)) }
  Choice("Started", THREE, v.started) { set(v.copy(started = it)) }
  Choice("Completed", THREE, v.completed) { set(v.copy(completed = it)) }
  Choice("Shown as", listOf("grid" to "Covers and titles", "covers" to "Covers", "list" to "List"), v.show) { set(v.copy(show = it)) }
  if (v.show != "list") Amount("Cover size", v.size, 80..200, 10, "") { set(v.copy(size = it)) }
}

/** What can be done with the series picked. */
@Composable
private fun PickedBar(picked: List<Long>, all: List<LibrarySeries>, categories: List<Category>, done: () -> Unit) {
  val app = app
  // Not the screen's: the work goes on when the bar goes away.
  val scope = app.scope
  var more by remember { mutableStateOf(false) }
  var sorting by remember { mutableStateOf(false) }
  var removing by remember { mutableStateOf(false) }
  fun does(what: suspend () -> Unit) {
    more = false
    done()
    scope.attempt(app) {
      what()
      app.changes.value++
    }
  }
  suspend fun mark(read: Boolean) {
    app.net.post("/api/series/read") {
      put("series", ids(picked))
      put("read", read)
    }
    app.reading.drop(app.reading.places.value.filterValues { it.series in picked }.keys)
  }
  Bar("${picked.size} picked", done) {
    PicButton(Pic.TAG, "Categories") { sorting = true }
    PicButton(Pic.CHECK, "Mark read") { does { mark(true) } }
    PicButton(Pic.MORE, "Menu") { more = true }
  }
  if (more) {
    Sheet({ more = false }) {
      Line("Keep unread chapters on this device", pic = Pic.DOWNLOAD, onClick = {
        does {
          for (id in picked) app.net.get<SeriesPage>("/api/series/$id").let { p -> app.offline.want(p, p.chapters.filter { !it.read }) }
        }
      })
      Line("Download unread chapters to the server", pic = Pic.DOWNLOADED, onClick = {
        does {
          for (id in picked) app.net.post("/api/downloads") { put("series", id); put("which", "unread") }
        }
      })
      Line("Mark unread", pic = Pic.BOOK, onClick = { does { mark(false) } })
      Line("Remove from the library", pic = Pic.TRASH, bad = true, onClick = { more = false; removing = true })
    }
  }
  if (sorting) CategorySheet(categories, all.filter { it.id in picked }.map { it.categories }, { sorting = false }) { add, remove ->
    does {
      app.net.post("/api/series/categories") { put("series", ids(picked)); put("add", ids(add)); put("remove", ids(remove)) }
    }
  }
  if (removing) Ask("Remove ${many(picked.size, "series", "series")}?", "What you read is remembered, should they come back.", "Remove", { removing = false }) {
    does { for (id in picked) app.net.put("/api/series/$id/library") { put("on", false) } }
  }
}

/** Which categories some series are in. One that only some of them are in stays as it is until it is tapped. */
@Composable
fun CategorySheet(all: List<Category>, now: List<List<Long>>, close: () -> Unit, set: (add: List<Long>, remove: List<Long>) -> Unit) {
  var changed by remember { mutableStateOf(emptyMap<Long, Boolean>()) }
  Sheet(close, "Categories") {
    if (all.isEmpty()) Empty("There are no categories yet. Make them under More.")
    for (c in all) {
      val some = now.count { c.id in it }
      val on = changed[c.id] ?: (some == now.size && some > 0)
      Toggle(c.name, on, if (c.id !in changed && some in 1..<now.size) "Some of them" else null) { changed = changed + (c.id to it) }
    }
    if (all.isNotEmpty()) {
      Push("Save", Modifier.fillMaxWidth().padding(16.dp), main = true, enabled = changed.isNotEmpty()) {
        close()
        set(changed.filterValues { it }.keys.toList(), changed.filterValues { !it }.keys.toList())
      }
    }
  }
}
