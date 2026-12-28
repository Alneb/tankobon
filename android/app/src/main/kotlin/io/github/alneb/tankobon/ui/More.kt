package io.github.alneb.tankobon.ui

import android.content.Intent
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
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
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.alneb.tankobon.About
import io.github.alneb.tankobon.AvailableExtension
import io.github.alneb.tankobon.BuildConfig
import io.github.alneb.tankobon.Categories
import io.github.alneb.tankobon.Category
import io.github.alneb.tankobon.Eink
import io.github.alneb.tankobon.Extensions
import io.github.alneb.tankobon.Queue
import io.github.alneb.tankobon.Share
import io.github.alneb.tankobon.Shares
import io.github.alneb.tankobon.UpdateSettings
import io.github.alneb.tankobon.UpdateStatus
import io.github.alneb.tankobon.json
import io.github.alneb.tankobon.now
import io.github.alneb.tankobon.quietly
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** A page that scrolls, under its bar. */
@Composable
private fun Page(title: String, back: (() -> Unit)?, actions: @Composable () -> Unit = {}, content: LazyListScope.() -> Unit) = Column(Modifier.fillMaxSize()) {
  Bar(title, back) { actions() }
  val list = rememberLazyListState()
  Box(Modifier.fillMaxSize()) {
    LazyColumn(Modifier.fillMaxSize(), list, flingBehavior = calmFling()) {
      content()
      item { Box(Modifier.navigationBarsPadding().padding(16.dp)) }
    }
    Paging(list, Modifier.align(Alignment.BottomEnd).navigationBarsPadding()) { list.page(it) }
  }
}

private fun LazyListScope.part(content: @Composable ColumnScope.() -> Unit) = item { Column(content = content) }

@Composable
fun MoreScreen(nav: Nav) {
  val app = app
  val view = LocalView.current
  val newer by app.updates.newer.collectAsStateWithLifecycle()
  val percent by app.updates.percent.collectAsStateWithLifecycle()
  val here by app.offline.here.collectAsStateWithLifecycle()
  val queue by app.offline.queue.collectAsStateWithLifecycle()
  var leaving by rememberSaveable { mutableStateOf(false) }
  val notes by app.notes.all.collectAsStateWithLifecycle()
  val unsent = notes.values.sumOf { n -> n.pages.keys.count { it in n.unsent || it !in n.stamps } }
  Page("More", null) {
    part {
      newer?.let { build ->
        Line("A newer version is ready", percent?.let { "$it % is here" } ?: "Tap to install build $build", pic = Pic.TOP, onClick = {
          app.scope.attempt(app) { app.updates.install(build)?.let { app.said.value = it } }
        })
      }
      Toggle("Incognito", app.prefs.incognito, "Your place is kept, History stays as it is") { app.prefs.incognito = it }
      Line("Downloads", listOfNotNull("${here.size} on this device", "${queue.size} on their way".takeIf { queue.isNotEmpty() }).joinToString(" · "), pic = Pic.DOWNLOAD, onClick = { nav.go(Spot.Chapters) })
      if (app.hasPen || notes.values.any { it.pages.isNotEmpty() }) Line("Notes", "What you wrote on pages", pic = Pic.PEN, onClick = { nav.go(Spot.Notes) })
      if (!app.prefs.guest) {
        Line("Categories", pic = Pic.TAG, onClick = { nav.go(Spot.Categories) })
        Line("Extensions", "Where series come from", pic = Pic.BROWSE, onClick = { nav.go(Spot.Extensions) })
        Line("Shared links", pic = Pic.SHARE, onClick = { nav.go(Spot.Shares) })
      }
      Line("Settings", pic = Pic.SETTINGS, onClick = { nav.go(Spot.Settings) })
      if (!app.prefs.guest) Line("The server’s settings", "When it looks for chapters and what it downloads", pic = Pic.UPDATES, onClick = { nav.go(Spot.ServerSettings) })
      if (Eink.on) Line("Clear the screen", "One black flash, which takes every ghost away", pic = Pic.REFRESH, onClick = { Eink.clear(view) })
      Label("Server")
      val about = rememberAnswer("about") { app.net.get<About>("/api/about") }
      Line(app.prefs.server.orEmpty().substringAfter("://"), about.value?.let { "tankobon ${it.version} · ${it.library} series" } ?: about.error, pic = Pic.LIBRARY)
      if (app.prefs.guest) Small("You read as a guest: what you read is remembered on this device only. Browsing sources and the history need an account with full access; when yours gets it, they show here by themselves.", Modifier.padding(horizontal = 16.dp), lines = 6)
      Line("Leave this server", "Chapters kept here go too", pic = Pic.CLOSE, bad = true, onClick = { leaving = true })
      Small("This app: ${BuildConfig.VERSION_NAME}", Modifier.padding(16.dp), colours.faint)
    }
  }
  if (leaving) Ask("Leave this server?", if (unsent > 0) "Everything of it on this device goes, also what you wrote on ${many(unsent, "page")}, which the server doesn’t have yet." else "Everything of it on this device goes. The server keeps what it knows.", "Leave", { leaving = false }) { app.scope.attempt(app) { app.leave() } }
}

@Composable
fun SettingsScreen(nav: Nav) {
  val app = app
  val p = app.prefs
  val activity = LocalActivity.current
  var ask by rememberSaveable { mutableStateOf(false) }
  Page("Settings", nav::back) {
    part {
      Label("Look")
      if (!Eink.on) Choice("Colours", listOf("system" to "As the device", "light" to "Light", "dark" to "Dark"), p.theme) { p.theme = it }
      Choice("E-ink screen", listOf("auto" to if (Eink.known) "Automatic (on)" else "Automatic (off)", "on" to "On", "off" to "Off"), p.eink) { p.eink = it }
      Small("Black on white, nothing that moves, and refreshes against ghosts.", Modifier.padding(horizontal = 16.dp), lines = 2)
      if (Eink.on && Eink.hidden(LocalContext.current)) {
        Line("Let tankobon use the fast refresh", "Your BOOX keeps it for the apps on its own list", pic = Pic.UPDATES, onClick = { ask = true })
      }
      Label("Reading")
      Choice("New series read", MODES, p.reader.mode) { p.reader = p.reader.copy(mode = it) }
      Toggle("Volume keys turn pages", p.reader.volumeKeys) { p.reader = p.reader.copy(volumeKeys = it) }
      Small("The rest is in the reader: tap the middle of a page, then the sliders.", Modifier.padding(horizontal = 16.dp), lines = 2)
      Label("Chapters on this device")
      Toggle("Over Wi-Fi only", p.wifiOnly) {
        p.wifiOnly = it
        app.offline.work()
      }
      Toggle("Remove a chapter once it is read", p.tidy) { p.tidy = it }
      Choice("When one is finished, fetch the next", listOf(0 to "None", 1 to "1", 3 to "3", 5 to "5"), p.ahead) { p.ahead = it }
      Label("Notices")
      Toggle("Tell me of new chapters", p.notices, "Looked for every six hours") {
        p.notices = it
        app.lookForChapters()
      }
      Label("This app")
      Line("Look for a newer version", "Looked for once a day by itself", pic = Pic.REFRESH, onClick = {
        app.scope.attempt(app) {
          app.updates.look(asked = true)
          app.said.value = if (app.updates.newer.value == null) "This is the newest one." else "There is a newer one, under More."
        }
      })
    }
  }
  if (ask && activity != null) {
    Ask("Use the fast refresh?", "The BOOX is asked to put tankobon on its list, which it keeps in its own settings. The app starts again. Scrolling then uses the screen’s fast mode.", "Ask it", { ask = false }) { Eink.askAccess(activity) }
  }
}

@Composable
fun ServerSettingsScreen(nav: Nav) {
  val app = app
  val answer = rememberAnswer("server settings") { app.net.get<UpdateStatus>("/api/library/update") }
  val categories = rememberAnswer("categories") { app.net.get<Categories>("/api/categories") }
  Column {
    if (answer.value == null) {
      Bar("The server’s settings", nav::back)
      Answered(answer) {}
      return@Column
    }
    val s = answer.value!!.settings
    fun set(new: UpdateSettings) {
      val old = answer.value ?: return
      answer.value = old.copy(settings = new)
      app.scope.attempt(app) {
        val text = app.net.send("/api/library/update/settings", "PUT", json.encodeToJsonElement(UpdateSettings.serializer(), new))
        // Answered brought into range, where it is answered.
        runCatching { json.decodeFromString<UpdateSettings>(text) }.onSuccess { answer.value = answer.value?.copy(settings = it) }
      }
    }
    Page("The server’s settings", nav::back) {
      part {
        Label("New chapters")
        Choice("Look for them", listOf(0 to "Never", 6 to "Every 6 hours", 12 to "Every 12", 24 to "Daily", 48 to "Every 2 days", 168 to "Weekly"), s.intervalHours) { set(s.copy(intervalHours = it)) }
        Toggle("Only when a release is due", s.smart, "As each series’ past releases say") { set(s.copy(smart = it)) }
        Toggle("Not for completed series", s.skipCompleted) { set(s.copy(skipCompleted = it)) }
        Toggle("Not for series with unread chapters", s.skipUnread) { set(s.copy(skipUnread = it)) }
        Toggle("Not for series not started", s.skipNotStarted) { set(s.copy(skipNotStarted = it)) }
        InCategories(categories.value, s.include, s.exclude) { on, off -> set(s.copy(include = on, exclude = off)) }
        Label("Downloads to the server")
        Toggle("New chapters download by themselves", s.autoDownload) { set(s.copy(autoDownload = it)) }
        if (s.autoDownload) {
          Toggle("Not one read already", s.downloadNewOnly, "Under another group or upload") { set(s.copy(downloadNewOnly = it)) }
          Toggle("Only with nothing else left to read", s.downloadIfCaughtUp) { set(s.copy(downloadIfCaughtUp = it)) }
          Choice("At most, for each series", listOf(0 to "All", 1 to "1", 3 to "3", 5 to "5", 10 to "10"), s.downloadLimit) { set(s.copy(downloadLimit = it)) }
          InCategories(categories.value, s.downloadInclude, s.downloadExclude) { on, off -> set(s.copy(downloadInclude = on, downloadExclude = off)) }
        }
        Choice("Keep downloaded ahead of you", listOf(0 to "None", 2 to "2", 3 to "3", 5 to "5", 10 to "10"), s.downloadAhead) { set(s.copy(downloadAhead = it)) }
        Choice("Delete a download once read", listOf(null to "Never", 0 to "At once", 1 to "1 chapter later", 2 to "2 later", 4 to "4 later"), s.deleteAfterRead) { set(s.copy(deleteAfterRead = it)) }
        Toggle("Also when marked read by hand", s.deleteOnMarkRead) { set(s.copy(deleteOnMarkRead = it)) }
      }
    }
  }
}

/** Categories that are meant, that are not, or neither. */
@Composable
private fun InCategories(all: Categories?, on: List<Long>, off: List<Long>, set: (List<Long>, List<Long>) -> Unit) {
  var open by rememberSaveable { mutableStateOf(false) }
  if (all == null || all.categories.isEmpty()) return
  val rows = all.categories + Category(0, "No category")
  fun names(ids: List<Long>) = rows.filter { it.id in ids }.joinToString { it.name }
  Line(
    "Categories", listOfNotNull(if (on.isEmpty()) "All" else "Only ${names(on)}", "without ${names(off)}".takeIf { off.isNotEmpty() }).joinToString(", "),
    onClick = { open = true },
  ) { Icon(Pic.NEXT, null, colour = colours.muted) }
  if (open) {
    Sheet({ open = false }, "Categories") {
      for (c in rows) {
        val now = if (c.id in on) 1 else if (c.id in off) -1 else 0
        Choice(c.name, listOf(0 to "Neither", 1 to "Only these", -1 to "Without"), now) { to ->
          set(if (to == 1) on - c.id + c.id else on - c.id, if (to == -1) off - c.id + c.id else off - c.id)
        }
      }
    }
  }
}

@Composable
fun ChaptersScreen(nav: Nav) {
  val app = app
  var there by rememberSaveable { mutableStateOf(false) }
  Column(Modifier.fillMaxSize()) {
    Bar("Downloads", nav::back)
    if (!app.prefs.guest) {
      Row {
        Tab("On this device", !there) { there = false }
        Tab("To the server", there) { there = true }
      }
      Rule()
    }
    if (there) ServerQueue(nav) else Here(nav)
  }
}

@Composable
private fun Here(nav: Nav) {
  val app = app
  val here by app.offline.here.collectAsStateWithLifecycle()
  val queue by app.offline.queue.collectAsStateWithLifecycle()
  val fetching by app.offline.fetching.collectAsStateWithLifecycle()
  var clearing by rememberSaveable { mutableStateOf(false) }
  val series = remember(here) { here.values.groupBy { it.series }.values.sortedBy { it[0].title.lowercase() } }
  LazyColumn(Modifier.fillMaxSize(), flingBehavior = calmFling()) {
    if (queue.isNotEmpty()) {
      item {
        Row(verticalAlignment = Alignment.CenterVertically) {
          Label("On their way", Modifier.weight(1f).padding(start = 16.dp, top = 16.dp, bottom = 6.dp))
          if (queue.any { it.error != null }) Push("Try again") { app.scope.launch { app.offline.again() } }
          PicButton(Pic.CLOSE, "Stop all") { app.scope.launch { app.offline.drop(queue.map { it.chapter }) } }
        }
        if (fetching == null && queue.any { it.error == null }) Small(if (app.prefs.wifiOnly) "Waiting for Wi-Fi" else "Waiting for a connection", Modifier.padding(horizontal = 16.dp))
      }
      items(queue, { "q${it.chapter}" }) { c ->
        val part = fetching?.takeIf { it.first == c.chapter }?.second?.let { (it * 100).toInt() }?.let { if (Eink.on) it / 25 * 25 else it }
        Line(c.title, listOfNotNull(c.name, part?.let { "$it %" }, c.error).joinToString(" · "), bad = c.error != null) {
          PicButton(Pic.CLOSE, "Stop") { app.scope.launch { app.offline.drop(listOf(c.chapter)) } }
        }
      }
    }
    if (series.isEmpty() && queue.isEmpty()) item { Empty("Chapters you keep here open without the server. A series has a button for it.") }
    if (series.isNotEmpty()) {
      item {
        Row(verticalAlignment = Alignment.CenterVertically) {
          Label("${size(here.values.sumOf { it.bytes })} here", Modifier.weight(1f).padding(start = 16.dp, top = 16.dp, bottom = 6.dp))
          PicButton(Pic.TRASH, "Remove all") { clearing = true }
        }
      }
      items(series, { it[0].series }) { some ->
        Line(some[0].title, "${many(some.size, "chapter")} · ${size(some.sumOf { it.bytes })}", onClick = { nav.go(Spot.Series(some[0].series)) }) {
          PicButton(Pic.TRASH, "Remove its chapters", colour = colours.muted) { app.scope.launch { app.offline.drop(some.map { it.chapter }) } }
        }
      }
    }
  }
  if (clearing) Ask("Remove every chapter?", "They can be fetched again.", "Remove", { clearing = false }) { app.scope.launch { app.offline.dropAll() } }
}

@Composable
private fun ServerQueue(nav: Nav) {
  val app = app
  val answer = rememberAnswer("queue") { app.net.get<Queue>("/api/downloads") }
  LaunchedEffect(Unit) {
    while (true) {
      delay(if (Eink.on) 8_000 else 2_000)
      quietly { answer.value = app.net.get("/api/downloads") }
    }
  }
  fun does(what: suspend () -> Unit) = app.scope.attempt(app) {
    what()
    answer.value = app.net.get("/api/downloads")
  }
  Answered(answer) { q ->
    LazyColumn(Modifier.fillMaxSize(), flingBehavior = calmFling()) {
      if (q.items.isEmpty()) {
        item { Empty("The server is downloading nothing.") }
        return@LazyColumn
      }
      item {
        Row(Modifier.padding(12.dp), Arrangement.spacedBy(8.dp)) {
          Push(if (q.paused) "Go on" else "Pause", pic = if (q.paused) Pic.PLAY else Pic.PAUSE) { does { app.net.post("/api/downloads/pause") { put("paused", !q.paused) } } }
          if (q.items.any { it.state == "failed" }) Push("Clear failed") { does { app.net.delete("/api/downloads") {} } }
          Push("Stop all") { does { app.net.delete("/api/downloads") { put("chapters", ids(q.items.map { it.chapterId })) } } }
        }
      }
      items(q.items, { it.chapterId }) { c ->
        val part = if (c.done != null && c.total != null) "${c.done} of ${c.total}" else null
        Line(c.seriesTitle, listOfNotNull(c.chapterName, part ?: c.state, c.error).joinToString(" · "), bad = c.state == "failed", onClick = { nav.go(Spot.Series(c.seriesId)) }) {
          PicButton(Pic.TOP, "First") { does { app.net.post("/api/downloads/move") { put("chapter", c.chapterId); put("top", true) } } }
          PicButton(Pic.CLOSE, "Stop") { does { app.net.delete("/api/downloads") { put("chapters", ids(listOf(c.chapterId))) } } }
        }
      }
    }
  }
}

@Composable
fun ExtensionsScreen(nav: Nav) {
  val app = app
  val answer = rememberAnswer("extensions") { app.net.get<Extensions>("/api/extensions") }
  var query by rememberSaveable { mutableStateOf("") }
  var repos by rememberSaveable { mutableStateOf(false) }
  var adding by rememberSaveable { mutableStateOf(false) }
  // Installing takes the server a while.
  var busy by remember { mutableStateOf(emptySet<String>()) }
  fun does(pkg: String, what: suspend () -> Unit) {
    busy = busy + pkg
    app.scope.attempt(app) {
      what()
      app.changes.value++
    }.invokeOnCompletion { busy = busy - pkg }
  }
  fun install(pkg: String) = does(pkg) { app.net.post("/api/extensions/$pkg") }
  val list = rememberLazyListState()
  Column(Modifier.fillMaxSize()) {
    Bar("Extensions", nav::back) {
      PicButton(Pic.REFRESH, "Look for newer ones") { app.scope.attempt(app) { answer.value = app.net.get("/api/extensions?refresh=true") } }
      PicButton(Pic.SETTINGS, "Repositories") { repos = true }
    }
    Field(query, { query = it }, "Search extensions", Modifier.fillMaxWidth().padding(12.dp), action = ImeAction.Search)
    Answered(answer) { a ->
      val have = a.installed.map { it.extension.pkg }.toSet()
      val words = query.trim().lowercase()
      val langs = app.prefs.langs ?: setOf("all", "en", java.util.Locale.getDefault().language)
      val rest = remember(a, words, langs) {
        a.available.filter { it.pkg !in have && (if (words.isEmpty()) it.langs.any { l -> l in langs } else words in it.name.lowercase()) }.sortedBy { it.name.lowercase() }
      }
      Box(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize(), list, flingBehavior = calmFling()) {
          if (a.repos.isEmpty()) item { Empty("Extensions come from repositories, and there is none yet.", "Add one") { adding = true } }
          val mine = a.installed.filter { words in it.extension.name.lowercase() }.sortedByDescending { it.hasUpdate }
          if (mine.isNotEmpty()) item { Label("Installed") }
          items(mine, { it.extension.pkg }) { one ->
            val e = one.extension
            Line(e.name, "${e.versionName}${if (one.hasUpdate) " · a newer one is there" else ""}") {
              if (e.pkg in busy) Small("one moment…") else {
                if (one.hasUpdate) Push("Update", main = true) { install(e.pkg) }
                PicButton(Pic.TRASH, "Remove", colour = colours.muted) { does(e.pkg) { app.net.delete("/api/extensions/${e.pkg}") } }
              }
            }
          }
          if (rest.isNotEmpty()) item { Label("To install") }
          items(rest, { "a ${it.pkg}" }) { e: AvailableExtension ->
            Line(e.name, "${if (e.langs.size > 3) "${e.langs.size} languages" else e.langs.joinToString { langName(it) }} · ${e.versionName}${if (e.nsfw) " · 18+" else ""}") {
              if (e.pkg in busy) Small("one moment…") else Push("Install") { install(e.pkg) }
            }
          }
        }
        Paging(list, Modifier.align(Alignment.BottomEnd).navigationBarsPadding()) { list.page(it) }
      }
      fun setRepos(urls: List<String>) = does("repos") {
        app.net.put("/api/extensions/repos") { put("urls", JsonArray(urls.map { JsonPrimitive(it) })) }
      }
      if (repos) {
        Sheet({ repos = false }, "Repositories") {
          for (r in a.repos) {
            Line(r.name ?: r.url, r.error ?: r.url, bad = r.error != null) {
              PicButton(Pic.TRASH, "Remove", colour = colours.muted) { setRepos(a.repos.map { it.url } - r.url) }
            }
          }
          Push("Add one", Modifier.fillMaxWidth().padding(16.dp)) { repos = false; adding = true }
        }
      }
      if (adding) AskText("Add a repository", "", "https://…/index.min.json", "Add", { adding = false }) { setRepos(a.repos.map { it.url } + it) }
    }
  }
}

@Composable
fun CategoriesScreen(nav: Nav) {
  val app = app
  val answer = rememberAnswer("categories") { app.net.getKept<Categories>("/api/categories") }
  var making by rememberSaveable { mutableStateOf(false) }
  var naming by remember { mutableStateOf<Category?>(null) }
  var removing by remember { mutableStateOf<Category?>(null) }
  fun does(what: suspend () -> Unit) = app.scope.attempt(app) {
    what()
    app.changes.value++
  }
  Page("Categories", nav::back, { PicButton(Pic.TAG, "New category") { making = true } }) {
    val all = answer.value?.categories.orEmpty()
    if (answer.value == null) item { Answered(answer) {} }
    if (answer.value != null && all.isEmpty()) item { Empty("Categories are the tabs of your library.", "Make one") { making = true } }
    items(all, { it.id }) { c ->
      Line(c.name, many(c.count, "series", "series"), onClick = { naming = c }) {
        val at = all.indexOf(c)
        fun move(by: Int) = does {
          val order = all.map { it.id }.toMutableList()
          order.add(at + by, order.removeAt(at))
          app.net.put("/api/categories/order") { put("ids", ids(order)) }
        }
        PicButton(Pic.UP, "Up", colour = if (at > 0) null else colours.soft) { if (at > 0) move(-1) }
        PicButton(Pic.DOWN, "Down", colour = if (at < all.size - 1) null else colours.soft) { if (at < all.size - 1) move(1) }
        PicButton(Pic.TRASH, "Delete", colour = colours.muted) { removing = c }
      }
    }
  }
  if (making) AskText("New category", "", "Name", "Make", { making = false }) { name -> does { app.net.post("/api/categories") { put("name", name) } } }
  naming?.let { c -> AskText("Rename", c.name, "Name", "Save", { naming = null }) { name -> does { app.net.send("/api/categories/${c.id}", "PATCH", buildJsonObject { put("name", name) }) } } }
  removing?.let { c -> Ask("Delete ${c.name}?", "Its series stay in the library.", "Delete", { removing = null }) { does { app.net.delete("/api/categories/${c.id}") } } }
}

@Composable
fun SharesScreen(nav: Nav) {
  val app = app
  val context = LocalContext.current
  val answer = rememberAnswer("shares") { app.net.get<Shares>("/api/shares") }
  var removing by remember { mutableStateOf<Share?>(null) }
  Page("Shared links", nav::back) {
    val all = answer.value?.shares
    if (all == null) item { Answered(answer) {} }
    if (all?.isEmpty() == true) item { Empty("Links to a series, for people without an account. A series makes them under its ⋯.") }
    items(all.orEmpty(), { it.token }) { s ->
      val until = s.expiresAt?.let { if (it < now()) "expired" else "until ${moment(it)}" } ?: "always"
      Line(s.seriesTitle, listOfNotNull(until, many(s.visits, "visit"), "password".takeIf { s.hasPassword }, "downloads".takeIf { s.download }).joinToString(" · "), onClick = {
        context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, app.net.url("/s/${s.token}/")), null))
      }) { PicButton(Pic.TRASH, "Remove", colour = colours.muted) { removing = s } }
    }
  }
  removing?.let { s ->
    Ask("Remove this link?", "Whoever has it can no longer read ${s.seriesTitle}.", "Remove", { removing = null }) {
      app.scope.attempt(app) {
        app.net.delete("/api/shares/${s.token}")
        answer.again()
      }
    }
  }
}
