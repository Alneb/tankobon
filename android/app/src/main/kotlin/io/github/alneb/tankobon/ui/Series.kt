package io.github.alneb.tankobon.ui

import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.alneb.tankobon.App
import io.github.alneb.tankobon.Categories
import io.github.alneb.tankobon.Chapter
import io.github.alneb.tankobon.ChapterView
import io.github.alneb.tankobon.Eink
import io.github.alneb.tankobon.SeriesPage
import io.github.alneb.tankobon.Share
import io.github.alneb.tankobon.at
import io.github.alneb.tankobon.json
import io.github.alneb.tankobon.missing
import io.github.alneb.tankobon.plain
import io.github.alneb.tankobon.putOrNull
import io.github.alneb.tankobon.shown
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.put

suspend fun LazyListState.page(way: Int) {
  scroll { scrollBy(way * layoutInfo.viewportSize.height * 0.85f) }
}

/** A series with this phone's own reading in it. */
suspend fun App.series(id: Long): SeriesPage = net.getKept("/api/series/$id")

/** The chapter to go on with: the one being read, else the first unread after the last read one, else the first unread. */
fun toRead(chapters: List<Chapter>): Chapter? {
  val last = chapters.filter { it.lastReadAt != null || it.lastPage > 0 }.maxByOrNull { it.lastReadAt ?: 0L }
  if (last != null && !last.read) return last
  val after = last?.let { chapters.drop(chapters.indexOf(it) + 1).firstOrNull { c -> !c.read } }
  return after ?: chapters.firstOrNull { !it.read }
}

@Composable
fun SeriesScreen(nav: Nav, id: Long) {
  val app = app
  val answer = rememberAnswer(id, kept = { app.net.kept<SeriesPage>("/api/series/$id") }) { app.series(id) }
  val offline by app.net.offline.collectAsStateWithLifecycle()
  val places by app.reading.places.collectAsStateWithLifecycle()
  val held by app.offline.here.collectAsStateWithLifecycle()
  val queue by app.offline.queue.collectAsStateWithLifecycle()
  val fetching by app.offline.fetching.collectAsStateWithLifecycle()
  var sheet by rememberSaveable { mutableStateOf<String?>(null) }
  var picked by rememberSaveable { mutableStateOf(emptyList<Long>()) }
  val list = rememberLazyListState()
  val guest = app.prefs.guest

  fun does(what: suspend () -> Unit) {
    sheet = null
    picked = emptyList()
    app.scope.attempt(app) {
      what()
      app.changes.value++
    }
  }
  BackCloses(picked.isNotEmpty()) { picked = emptyList() }

  Column(Modifier.fillMaxSize()) {
    val page = answer.value
    val chapters = remember(page, places) { page?.chapters.orEmpty().map { it.at(places[it.id]) } }

    // Most open the chapter they are at.
    val soon = remember(chapters) { toRead(chapters) }
    LaunchedEffect(soon?.id) { soon?.let { app.ahead.warm(it) } }

    suspend fun mark(some: Collection<Long>, read: Boolean) {
      if (guest) return app.reading.mark(id, some, read)
      app.net.post("/api/chapters/read") {
        put("ids", ids(some))
        put("read", read)
      }
      app.reading.drop(some)
    }

    if (picked.isNotEmpty() && page != null) {
      val some = chapters.filter { it.id in picked }
      Bar("${picked.size} picked", { picked = emptyList() }) {
        PicButton(Pic.CHECK, "Mark read") { val p = picked; does { mark(p, true) } }
        PicButton(Pic.DOWNLOAD, "Keep on this device") { does { app.offline.want(page, some) } }
        PicButton(Pic.MORE, "Menu") { sheet = "picked" }
      }
      if (sheet == "picked") {
        Sheet({ sheet = null }) {
          Line("Mark unread", pic = Pic.BOOK, onClick = { val p = picked; does { mark(p, false) } })
          if (picked.size == 1) {
            Line("Mark all before it read", pic = Pic.CHECK, onClick = {
              val before = chapters.takeWhile { it.id != picked[0] }.map { it.id }
              does { mark(before, true) }
            })
          }
          if (!guest) {
            val on = some.any { !it.bookmarked }
            Line(if (on) "Bookmark" else "Remove the bookmark", pic = Pic.BOOKMARK, onClick = {
              does { for (c in some) app.net.put("/api/chapters/${c.id}/bookmark") { put("on", on) } }
            })
            Line("Download to the server", pic = Pic.DOWNLOADED, onClick = { val p = picked; does { app.net.post("/api/downloads") { put("chapters", ids(p)) } } })
            if (some.any { it.downloaded } && page.series.source != "0") {
              Line("Delete the server’s download", pic = Pic.TRASH, bad = true, onClick = {
                does { app.net.delete("/api/downloads/files") { put("chapters", ids(some.filter { it.downloaded }.map { it.id })) } }
              })
            }
          }
          if (some.any { it.id in held }) Line("Remove from this device", pic = Pic.TRASH, bad = true, onClick = { val p = picked; does { app.offline.drop(p) } })
        }
      }
    } else {
      Bar(page?.series?.title ?: "", nav::back, if (offline) "Offline: as last seen" else null) {
        if (page != null) {
          val view = ChapterView.of(page.series.chapterView)
          PicButton(Pic.DOWNLOAD, "Keep chapters on this device") { sheet = "keep" }
          PicButton(Pic.FILTER, "Show and sort", on = view.filtering) { sheet = "view" }
          PicButton(Pic.MORE, "Menu") { sheet = "more" }
        }
      }
    }

    Answered(answer) { p ->
      val view = ChapterView.of(p.series.chapterView)
      val shown = remember(chapters, view, held) { chapters.shown(view, here = held.keys) }
      val next = remember(chapters, view) { toRead(chapters.shown(view.copy(downloaded = 0, unread = 0, bookmarked = 0), ordered = false)) }
      val content: @Composable () -> Unit = {
        Box(Modifier.fillMaxSize()) {
          LazyColumn(Modifier.fillMaxSize(), list, flingBehavior = calmFling()) {
            item(key = "head") { Head(nav, p, chapters, next) }
            itemsIndexed(shown, { _, c -> c.id }) { i, c ->
              // Between this one and the one above it, in a list that is in order.
              val gap = if (view.sort != "date" && !view.filtering) missing(shown.getOrNull(i - 1), c) else 0
              if (gap > 0) Small("${many(gap, "chapter")} missing", Modifier.padding(horizontal = 16.dp, vertical = 6.dp), colours.warn)
              ChapterLine(
                c, view, c.id in picked, c.id in held, queue.any { it.chapter == c.id }, fetching?.takeIf { it.first == c.id }?.second,
                hold = { if (c.id !in picked) picked = picked + c.id },
                tap = { if (picked.isEmpty()) nav.go(Spot.Read(id, c.id)) else picked = if (c.id in picked) picked - c.id else picked + c.id },
              )
            }
            item(key = "end") { Box(Modifier.navigationBarsPadding().padding(24.dp)) }
          }
          Paging(list, Modifier.align(Alignment.BottomEnd).navigationBarsPadding()) { list.page(it) }
        }
      }
      if (Eink.on) content() else PullToRefreshBox(answer.loading && answer.value != null, {
        // On the phone too this asks the source, as pulling a series does in other readers.
        app.scope.attempt(app) {
          if (!guest && p.series.inLibrary) app.net.post("/api/series/$id/refresh")
          app.prefs.covers++
        }.invokeOnCompletion { answer.again() }
      }) { content() }

      when (sheet) {
        "view" -> ChapterViewSheet(view, chapters, { sheet = null }) { v ->
          app.scope.attempt(app) {
            val text = json.encodeToString(ChapterView.serializer(), v)
            answer.value = p.copy(series = p.series.copy(chapterView = text))
            if (!guest) app.net.send("/api/series/$id/chapter-view", "PUT", json.parseToJsonElement(text))
          }
        }
        "keep" -> Sheet({ sheet = null }, "Keep on this device") {
          val unread = chapters.shown(view.copy(downloaded = 0), ordered = false, here = held.keys).filter { !it.read && it.id !in held }
          for (n in listOf(1, 5, 10)) Line("The next ${if (n == 1) "chapter" else "$n chapters"}", pic = Pic.DOWNLOAD, onClick = { does { app.offline.want(p, unread.take(n)) } })
          Line("All unread", many(unread.size, "chapter"), pic = Pic.DOWNLOAD, onClick = { does { app.offline.want(p, unread) } })
          Line("Everything", many(chapters.size, "chapter"), pic = Pic.DOWNLOAD, onClick = { does { app.offline.want(p, chapters) } })
          val mine = chapters.filter { it.id in held }
          if (mine.any { it.read }) Line("Remove those read", many(mine.count { it.read }, "chapter"), pic = Pic.TRASH, onClick = { does { app.offline.drop(mine.filter { it.read }.map { it.id }) } })
          if (mine.isNotEmpty()) Line("Remove all from this device", many(mine.size, "chapter"), pic = Pic.TRASH, bad = true, onClick = { does { app.offline.drop(mine.map { it.id }) } })
        }
        "more" -> MoreSheet(nav, p, { sheet = it }, ::does)
        "categories" -> {
          val all = rememberAnswer("categories") { app.net.getKept<Categories>("/api/categories") }
          all.value?.let { c ->
            CategorySheet(c.categories, listOf(p.series.categories), { sheet = null }) { add, remove ->
              does { app.net.post("/api/series/categories") { put("series", ids(listOf(id))); put("add", ids(add)); put("remove", ids(remove)) } }
            }
          }
        }
        "remove" -> Ask("Remove ${p.series.title}?", "What you read is remembered, should it come back.", "Remove", { sheet = null }) {
          does { app.net.put("/api/series/$id/library") { put("on", false) } }
        }
        "share" -> ShareSheet(id) { sheet = null }
      }
    }
  }
}

@Composable
private fun MoreSheet(nav: Nav, p: SeriesPage, open: (String?) -> Unit, does: (suspend () -> Unit) -> Unit) {
  val app = app
  val s = p.series
  val context = LocalContext.current
  val site = p.source?.baseUrl?.takeIf { s.url.startsWith("/") }?.plus(s.url) ?: s.url.takeIf { it.startsWith("http") }
  Sheet({ open(null) }) {
    if (!app.prefs.guest) {
      Line("Look for new chapters", pic = Pic.REFRESH, onClick = {
        does {
          app.net.post("/api/series/${s.id}/refresh")
          app.prefs.covers++
        }
      })
      if (s.inLibrary) {
        Line("Categories", pic = Pic.TAG, onClick = { open("categories") })
        if (s.source != "0") {
          Line("Move to another source", "With what you read, its categories and settings", pic = Pic.MIGRATE, onClick = { open(null); nav.go(Spot.Search(s.title, s.id)) })
          Choice("New chapters download to the server", listOf(null to "As its categories", true to "Always", false to "Never"), s.autoDownload) { on ->
            does { app.net.put("/api/series/${s.id}/auto-download") { putOrNull("on", on?.let { JsonPrimitive(it) }) } }
          }
          Choice("Look for chapters", listOf(null to "As it releases", 1 to "Daily", 7 to "Weekly", 28 to "Monthly"), s.fetchInterval.takeIf { s.intervalSet }) { days ->
            does { app.net.put("/api/series/${s.id}/interval") { putOrNull("days", days?.let { JsonPrimitive(it) }) } }
          }
        }
        Line("Share with a link", pic = Pic.SHARE, onClick = { open("share") })
        Line("Remove from the library", pic = Pic.TRASH, bad = true, onClick = { open("remove") })
      }
    }
    if (site != null) {
      Line("Open its website", site.substringAfter("://").substringBefore('/'), pic = Pic.BROWSE, onClick = {
        open(null)
        runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, android.net.Uri.parse(site))) }.onFailure { app.said.value = "There is no browser." }
      })
    }
  }
}

@Composable
private fun Head(nav: Nav, p: SeriesPage, chapters: List<Chapter>, next: Chapter?) = Column(Modifier.background(colours.panel)) {
  val app = app
  val s = p.series
  Row(Modifier.padding(16.dp), Arrangement.spacedBy(16.dp)) {
    Cover(coverUrl(s.id, 160.dp), null, Modifier.size(112.dp, 168.dp))
    Column(Modifier.weight(1f), Arrangement.spacedBy(5.dp)) {
      Text(s.title, color = colours.ink, fontSize = 20.sp, lineHeight = 26.sp, fontWeight = FontWeight.SemiBold)
      val who = listOfNotNull(s.author, s.artist).filter { it.isNotBlank() }.distinct().joinToString(" · ")
      if (who.isNotEmpty()) Small(who, lines = 2)
      Small(listOfNotNull(status(s.status), if (s.source == "0") "Library folder" else p.source?.name).joinToString(" · "))
      Small("${chapters.count { it.read }} of ${many(chapters.size, "chapter")} read")
      if (!s.inLibrary && !app.prefs.guest) {
        Push("Add to the library", pic = Pic.LIBRARY) {
          app.scope.attempt(app) {
            app.net.put("/api/series/${s.id}/library") { put("on", true) }
            app.changes.value++
          }
        }
      }
    }
  }
  if (next != null) {
    val started = next.lastPage > 0 || chapters.any { it.read }
    val label = next.numberLabel?.let { "chapter $it" } ?: next.name
    Push(if (started) "Continue with $label" else "Start with $label", Modifier.fillMaxWidth().padding(horizontal = 16.dp), main = true, pic = Pic.PLAY) { nav.go(Spot.Read(s.id, next.id)) }
  }
  About(s.description, s.genres)
  Label(many(chapters.size, "chapter"))
  Rule()
}

/** The words about a series, short until tapped, and its genres. */
@Composable
fun About(description: String?, genres: List<String>) {
  var whole by rememberSaveable { mutableStateOf(false) }
  val text = remember(description) { plain(description.orEmpty()) }
  if (text.isNotEmpty()) {
    Text(
      text, Modifier.clickable { whole = !whole }.padding(horizontal = 16.dp, vertical = 12.dp), color = colours.muted, fontSize = 14.sp, lineHeight = 20.sp,
      maxLines = if (whole) Int.MAX_VALUE else 3, overflow = TextOverflow.Ellipsis,
    )
  }
  if (genres.isNotEmpty() && (whole || text.isEmpty())) {
    FlowRow(Modifier.padding(horizontal = 16.dp), Arrangement.spacedBy(6.dp), Arrangement.spacedBy(6.dp)) {
      for (g in genres) Small(g, Modifier.background(colours.soft, RoundedCornerShape(3.dp)).padding(horizontal = 8.dp, vertical = 3.dp), colours.ink)
    }
  }
}

fun status(s: String) = s.replace('_', ' ').replaceFirstChar { it.uppercase() }.takeIf { it != "Unknown" }

@Composable
private fun ChapterLine(
  c: Chapter, view: ChapterView, picked: Boolean, here: Boolean, waits: Boolean, fetched: Float?, hold: () -> Unit, tap: () -> Unit,
) = Row(
  Modifier.fillMaxWidth().background(if (picked) colours.soft else colours.panel).combinedClickable(onLongClick = hold, onClick = tap)
    .heightIn(min = 58.dp).padding(horizontal = 16.dp, vertical = 8.dp),
  Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
) {
  Column(Modifier.weight(1f)) {
    val name = if (view.title == "number" && c.numberLabel != null) "Chapter ${c.numberLabel}" else c.name
    Text(
      name, color = if (c.read) colours.faint else colours.ink, fontSize = 15.sp, lineHeight = 20.sp, maxLines = 2, overflow = TextOverflow.Ellipsis,
      fontWeight = if (c.read) FontWeight.Normal else FontWeight.Medium,
    )
    val place = if (!c.read && c.lastPage > 0) "page ${c.lastPage + 1}" + (c.pageCount?.let { " of $it" } ?: "") else null
    Small(listOfNotNull(moment(c.uploadedAt ?: c.fetchedAt).takeIf { it.isNotEmpty() }, place, c.scanlator?.takeIf { it.isNotBlank() }, "read".takeIf { c.read && Eink.on }).joinToString(" · "))
  }
  if (c.bookmarked) Icon(Pic.BOOKMARK, "Bookmarked", colour = colours.accent, size = 17.dp)
  when {
    picked -> Icon(Pic.CHECK, "Picked")
    here -> Icon(Pic.DOWNLOADED, "On this device", colour = colours.ok, size = 19.dp)
    // A step of a quarter on e-ink: each number is a refresh.
    fetched != null -> Small("${(fetched * 100).toInt().let { if (Eink.on) it / 25 * 25 else it }} %")
    waits -> Small("waits")
  }
}

@Composable
private fun ChapterViewSheet(v: ChapterView, chapters: List<Chapter>, close: () -> Unit, set: (ChapterView) -> Unit) = Sheet(close, "Chapters") {
  val three = listOf(0 to "All", 1 to "Only", -1 to "Without")
  Choice("Sort by", listOf("source" to "Source", "number" to "Number", "date" to "Date"), v.sort) { set(v.copy(sort = it)) }
  Toggle("Newest first", v.desc) { set(v.copy(desc = it)) }
  Choice("Unread", three, v.unread) { set(v.copy(unread = it)) }
  Choice("Downloaded, there or here", three, v.downloaded) { set(v.copy(downloaded = it)) }
  Choice("Bookmarked", three, v.bookmarked) { set(v.copy(bookmarked = it)) }
  Choice("Title", listOf("name" to "Its name", "number" to "Its number"), v.title) { set(v.copy(title = it)) }
  val groups = chapters.groupingBy { it.scanlator?.trim().orEmpty() }.eachCount().filterKeys { it.isNotEmpty() }.entries.sortedByDescending { it.value }
  if (groups.size > 1) {
    Label("Translated by")
    for ((name, count) in groups) Toggle(name, name !in v.excluded, many(count, "chapter")) { on -> set(v.copy(excluded = if (on) v.excluded - name else v.excluded + name)) }
  }
}

/** A link that lets anyone who has it read this series. */
@Composable
private fun ShareSheet(id: Long, close: () -> Unit) {
  val app = app
  val context = LocalContext.current
  var password by rememberSaveable { mutableStateOf("") }
  var days by rememberSaveable { mutableStateOf<Int?>(30) }
  var download by rememberSaveable { mutableStateOf(false) }
  Sheet(close, "Share with a link") {
    Choice("It works for", listOf(1 to "A day", 7 to "A week", 30 to "A month", null to "Always"), days) { days = it }
    Toggle("They may download chapters", download) { download = it }
    Field(password, { password = it }, "Password, if you want one", Modifier.fillMaxWidth().padding(horizontal = 16.dp), secret = true)
    Push("Make the link", Modifier.fillMaxWidth().padding(16.dp), main = true, pic = Pic.SHARE) {
      close()
      app.scope.attempt(app) {
        val made = json.decodeFromString<Share>(
          app.net.post("/api/series/$id/shares") {
            if (password.isNotEmpty()) put("password", password)
            put("download", download)
            put("expires_in", days?.let { JsonPrimitive(it * 86_400) } ?: JsonNull)
          },
        )
        context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, app.net.url("/s/${made.token}/")), null))
      }
    }
  }
}
