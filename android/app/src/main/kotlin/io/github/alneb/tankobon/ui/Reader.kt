package io.github.alneb.tankobon.ui

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.VerticalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.toSize
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import io.github.alneb.tankobon.Chapter
import io.github.alneb.tankobon.ChapterView
import io.github.alneb.tankobon.Eink
import io.github.alneb.tankobon.Leaf
import io.github.alneb.tankobon.MainActivity
import io.github.alneb.tankobon.Pages
import io.github.alneb.tankobon.Place
import io.github.alneb.tankobon.ReaderPrefs
import io.github.alneb.tankobon.SeriesPage
import io.github.alneb.tankobon.Tap
import io.github.alneb.tankobon.at
import io.github.alneb.tankobon.json
import io.github.alneb.tankobon.leaves
import io.github.alneb.tankobon.missing
import io.github.alneb.tankobon.neighbour
import io.github.alneb.tankobon.now
import io.github.alneb.tankobon.refreshes
import io.github.alneb.tankobon.shown
import io.github.alneb.tankobon.tapAt
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.put

val MODES = listOf("rtl" to "Right to left", "ltr" to "Left to right", "vertical" to "Top to bottom", "webtoon" to "Strip", "gaps" to "Strip with gaps")

/** The reading mode kept with a series, by any of its readers. */
fun modeOf(options: String?): String? = runCatching {
  ((json.parseToJsonElement(options!!) as JsonObject)["mode"] as JsonPrimitive).content.takeIf { m -> MODES.any { it.first == m } }
}.getOrNull()

/** What the bars and the keys ask of the pages, whichever way those lie. */
private class Turner {
  var turn: (Int) -> Unit = {}
  var goTo: (Int) -> Unit = {}
}

@Composable
fun ReaderScreen(nav: Nav, spot: Spot.Read) {
  val app = app
  val series = rememberAnswer(spot.series, kept = { app.net.kept<SeriesPage>("/api/series/${spot.series}") }) { app.series(spot.series) }
  val pages = rememberAnswer(spot.chapter) {
    app.loaded.await()
    app.offline.here.value[spot.chapter]?.pages ?: app.net.get<Pages>("/api/chapters/${spot.chapter}/pages").count
  }
  val page = series.value
  val count = pages.value
  val chapter = page?.chapters?.find { it.id == spot.chapter }
  if (page == null || count == null || chapter == null) {
    val error = pages.error ?: series.error ?: if (page != null && !series.loading) "This chapter is no longer there." else null
    Column(Modifier.fillMaxSize()) {
      Bar(chapter?.name.orEmpty(), nav::back)
      if (error != null) Empty(error, "Try again") { series.again(); pages.again() } else Waiting()
    }
    return
  }
  if (count == 0) {
    Column { Bar(chapter.name, nav::back); Empty("This chapter has no pages.") }
    return
  }
  key(spot.chapter) { Reader(nav, page, chapter, count, spot) { series.value = it } }
}

@Composable
private fun Reader(nav: Nav, page: SeriesPage, chapter: Chapter, count: Int, spot: Spot.Read, changed: (SeriesPage) -> Unit) {
  val app = app
  val view = LocalView.current
  val context = LocalContext.current
  val activity = LocalActivity.current
  val scope = rememberCoroutineScope()
  val prefs = app.prefs.reader
  val known = remember { chapter.at(app.reading.places.value[chapter.id]) }
  val start = remember { spot.page?.coerceIn(0, count - 1) ?: if (spot.end) count - 1 else if (known.read) 0 else known.lastPage.coerceIn(0, count - 1) }
  var at by rememberSaveable { mutableIntStateOf(start) }
  var atEnd by rememberSaveable { mutableStateOf(false) }
  var bars by rememberSaveable { mutableStateOf(false) }
  var settings by rememberSaveable { mutableStateOf(false) }
  var guessed by rememberSaveable { mutableStateOf<String?>(null) }
  val own = modeOf(page.series.readerOptions)
  val mode = own ?: guessed ?: prefs.mode
  val strip = mode == "webtoon" || mode == "gaps"
  val turner = remember { Turner() }
  val desk = remember { Desk(app, page, chapter, view) }

  val order = remember(page) { page.chapters.shown(ChapterView.of(page.series.chapterView).copy(unread = 0, downloaded = 0, bookmarked = 0), keep = chapter.id, ordered = false) }
  val next = remember(order) { order.neighbour(chapter.id, 1) }
  val previous = remember(order) { order.neighbour(chapter.id, -1) }
  fun open(c: Chapter, end: Boolean = false) = nav.swap(Spot.Read(page.series.id, c.id, end))

  // Reading time: a page that lies open for longer than three minutes was left open.
  var since by remember { mutableStateOf(System.currentTimeMillis()) }
  var seconds by remember { mutableIntStateOf(0) }
  val saved = remember { intArrayOf(-1, 0) }
  fun count() {
    val t = System.currentTimeMillis()
    seconds += ((t - since) / 1000).coerceIn(0, 180).toInt()
    since = t
  }
  fun save() {
    count()
    // Only a note was looked at: the place in the chapter stays.
    if (spot.page == at && saved[0] == -1) return
    val read = at >= count - 1 || atEnd
    if (saved[0] == at && (saved[1] == 1) == read && seconds < 5) return
    saved[0] = at
    saved[1] = if (read) 1 else 0
    val place = Place(page.series.id, at, read, seconds, now(), app.prefs.incognito)
    seconds = 0
    app.scope.launch { app.reading.save(chapter.id, place) }
  }
  LaunchedEffect(at, atEnd) {
    if (at < count - 1 && !atEnd) delay(2_000)
    save()
  }
  LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { save() }
  LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { since = System.currentTimeMillis() }
  DisposableEffect(Unit) {
    onDispose {
      save()
      app.scope.launch {
        // Only now: until here its pages were on the screen.
        if (saved[1] == 1) app.offline.finished(page, chapter.id)
        app.changes.value++
      }
    }
  }

  // The whole screen is the page; the system's bars come with the reader's own.
  DisposableEffect(bars, prefs.awake) {
    val window = activity?.window
    val system = window?.let { WindowCompat.getInsetsController(it, view) }
    system?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    if (bars) system?.show(WindowInsetsCompat.Type.systemBars()) else system?.hide(WindowInsetsCompat.Type.systemBars())
    view.keepScreenOn = prefs.awake
    onDispose {
      view.keepScreenOn = false
      system?.show(WindowInsetsCompat.Type.systemBars())
    }
  }
  DisposableEffect(turner, bars, settings) {
    val main = activity as? MainActivity
    main?.keys = if (settings) null else { way -> turner.turn(way) }
    onDispose { main?.keys = null }
  }
  BackCloses(bars) { bars = false }
  BackCloses(desk.on) { desk.on = false }
  QuickLine(desk)

  val ground = when (prefs.ground) {
    "white" -> Color.White
    "grey" -> Color(0xff7f7f7f)
    else -> Color.Black
  }
  val ink = if (prefs.ground == "black") Color.White else Color.Black
  val filter = remember(prefs) { pageColours(prefs)?.let { ColorFilter.colorMatrix(it) } }
  var backAsked by remember { mutableStateOf(0L) }

  // Left is left here, also where the language runs the other way.
  CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
    BoxWithConstraints(Modifier.fillMaxSize().background(ground)) {
      val (w, h) = constraints.maxWidth to constraints.maxHeight
      val store = remember(chapter.id, w, h, prefs.crop, strip) { PageStore(app, context, scope, chapter.id, count, w, h, prefs.crop, strip) }
      store.noted = { it in desk.pages }
      LaunchedEffect(store, desk.on) { store.showWhole(desk.on) }
      LaunchedEffect(store, at) {
        store.near(at)
        if (next != null && at >= count - 3 && next.id !in app.offline.here.value) {
          delay(1_500)
          runCatching { app.net.get<Pages>("/api/chapters/${next.id}/pages") }.onSuccess { store.peek(next.id) }
        }
      }
      // Nobody said how this series is read, and its pages are strips.
      LaunchedEffect(store) { snapshotFlow { store.shapes.values.count { it < 0.4f } }.collect { if (it >= 2 && own == null && !strip) guessed = "webtoon" } }

      /** Whether the tap was for the bars; any other is done here. */
      fun tapped(where: Offset): Boolean {
        if (bars) {
          bars = false
          return false
        }
        // The hand that writes touches too: only a swipe turns now.
        if (desk.on) return false
        val layout = if (prefs.taps != "auto") prefs.taps else if (strip || mode == "vertical") "l" else "rl"
        when (tapAt(layout, where.x / w, where.y / h, prefs.mirror)) {
          Tap.NEXT -> turner.turn(1)
          Tap.PREVIOUS -> turner.turn(-1)
          Tap.LEFT -> turner.turn(if (mode == "rtl") 1 else -1)
          Tap.RIGHT -> turner.turn(if (mode == "rtl") -1 else 1)
          Tap.MENU -> return true
        }
        return false
      }

      val back = {
        when {
          previous == null -> app.said.value = "This is the first chapter."
          System.currentTimeMillis() - backAsked < 3_000 -> open(previous, end = true)
          else -> {
            // A turn too many should not lose the place.
            backAsked = System.currentTimeMillis()
            app.said.value = "Once more for the chapter before."
          }
        }
      }
      val forward = { if (next != null) open(next) else app.said.value = "This is the last chapter." }
      val end: @Composable () -> Unit = { End(chapter, next, ink, forward, nav::back) }
      val menu = { bars = true }

      if (strip) {
        Strip(store, desk, at, mode == "gaps", prefs, filter, ink, turner, ::tapped, menu, back, forward, end) { n, e -> at = n; atEnd = e }
      } else {
        val spread = mode != "vertical" && (prefs.spread == "on" || (prefs.spread == "auto" && w > h))
        val wide = store.shapes.filterValues { it > 1f }.keys.toSet()
        val all = remember(count, wide, spread, prefs.coverAlone, prefs.split) { leaves(count, wide, spread, prefs.coverAlone, prefs.split) }
        Paged(store, desk, all, at, mode, prefs, filter, ink, turner, ::tapped, menu, back, forward, end) { n, e -> at = n; atEnd = e }
      }

      if (prefs.number && !bars) {
        Text(
          "${at + 1} / $count", Modifier.align(Alignment.BottomCenter).padding(bottom = 4.dp).background(ground.copy(alpha = 0.7f)).padding(horizontal = 6.dp),
          color = ink, fontFamily = Mono, fontSize = 11.sp,
        )
      }
      if (desk.on) DeskBar(desk, at, Modifier.align(Alignment.TopCenter))
      if (bars) {
        Column(Modifier.align(Alignment.TopCenter)) {
          Bar(page.series.title, nav::back, chapter.name) {
            PicButton(Pic.PEN, "Write on the page") { bars = false; desk.on = true }
            if (!app.prefs.guest) {
              PicButton(Pic.BOOKMARK, if (chapter.bookmarked) "Remove the bookmark" else "Bookmark", on = chapter.bookmarked) {
                val on = !chapter.bookmarked
                app.scope.attempt(app) {
                  app.net.put("/api/chapters/${chapter.id}/bookmark") { put("on", on) }
                  changed(page.copy(chapters = page.chapters.map { if (it.id == chapter.id) it.copy(bookmarked = on) else it }))
                }
              }
            }
            if (Eink.on) PicButton(Pic.REFRESH, "Clear the screen") { bars = false; view.postDelayed({ Eink.clear(view) }, 120) }
            PicButton(Pic.SETTINGS, "Reader settings") { settings = true }
          }
        }
        Column(Modifier.align(Alignment.BottomCenter).background(colours.panel).navigationBarsPadding()) {
          Rule()
          Row(Modifier.padding(horizontal = 4.dp, vertical = 4.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
            // On the side they lie on: right to left, the next chapter is on the left.
            val sides = if (mode == "rtl") next to previous else previous to next
            Beside(sides.first, sides.first === next, Pic.BACK, ::open)
            PageSlider(at, count, mode == "rtl", Modifier.weight(1f)) { turner.goTo(it) }
            Beside(sides.second, sides.second === next, Pic.NEXT, ::open)
          }
        }
      }
      if (settings) {
        ReaderSettings(mode, prefs, { settings = false }, { app.prefs.reader = it }) { m ->
          guessed = null
          val text = JsonObject(mapOf("mode" to JsonPrimitive(m)))
          changed(page.copy(series = page.series.copy(readerOptions = text.toString())))
          if (!app.prefs.guest) app.scope.attempt(app) { app.net.send("/api/series/${page.series.id}/reader", "PUT", text) }
        }
      }
    }
  }
}

@Composable
private fun Beside(c: Chapter?, isNext: Boolean, pic: Pic, open: (Chapter) -> Unit) =
  PicButton(pic, if (isNext) "Next chapter" else "Chapter before", colour = if (c == null) colours.soft else null) { c?.let(open) }

@Composable
private fun PageSlider(at: Int, count: Int, fromRight: Boolean, modifier: Modifier, go: (Int) -> Unit) = Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
  if (Eink.on) {
    // Steps in place of a slider, which would be drawn for every move of the finger.
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
      // The long steps only where there is room for them.
      val steps = if (LocalConfiguration.current.screenWidthDp >= 560) listOf(-10, -1, 1, 10) else listOf(-1, 1)
      fun step(by: Int) = @Composable { Push(if (by > 0) "+$by" else "−${-by}") { go((at + by).coerceIn(0, count - 1)) } }
      val sides = if (fromRight) steps.reversed() else steps
      sides.take(sides.size / 2).forEach { step(it)() }
      Text("${at + 1} / $count", color = colours.ink, fontFamily = Mono, fontSize = 14.sp)
      sides.drop(sides.size / 2).forEach { step(it)() }
    }
  } else if (count > 1) {
    var held by remember(at) { mutableFloatStateOf(at.toFloat()) }
    Text("${held.roundToInt() + 1} / $count", color = colours.muted, fontFamily = Mono, fontSize = 12.sp)
    Slider(
      held, { held = it }, Modifier.graphicsLayer { if (fromRight) scaleX = -1f }.semantics { contentDescription = "Page" },
      valueRange = 0f..(count - 1).toFloat(), onValueChangeFinished = { go(held.roundToInt()) },
    )
  }
}

/** After the last page: what was finished, and what comes. */
@Composable
private fun End(chapter: Chapter, next: Chapter?, ink: Color, go: () -> Unit, leave: () -> Unit) = Column(
  Modifier.fillMaxSize().padding(32.dp), Arrangement.spacedBy(12.dp, Alignment.CenterVertically), Alignment.CenterHorizontally,
) {
  Text("Finished", color = ink.copy(alpha = 0.7f), fontSize = 13.sp)
  Text(chapter.name, color = ink, fontSize = 17.sp, textAlign = TextAlign.Center)
  if (next == null) {
    Text("That was the last chapter.", Modifier.padding(top = 16.dp), color = ink.copy(alpha = 0.7f))
    Push("Back to the series", main = true, onClick = leave)
  } else {
    Text("Next", Modifier.padding(top = 16.dp), color = ink.copy(alpha = 0.7f), fontSize = 13.sp)
    Text(next.name, color = ink, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
    val gap = missing(chapter, next)
    if (gap > 0) Text("${many(gap, "chapter")} missing between them", color = ink, fontSize = 13.sp)
    Push("Read on", main = true, pic = Pic.PLAY, onClick = go)
  }
}

/** One finger: a tap, a page moved, or a swipe; two: larger and smaller. */
private fun Modifier.fingers(key: Any?, zoom: Zoom?, tap: (Offset) -> Unit, swipe: (Offset) -> Unit) = pointerInput(key) {
  awaitEachGesture {
    val down = awaitFirstDown(requireUnconsumed = false)
    val slop = viewConfiguration.touchSlop
    var moved = false
    var two = false
    var mine = false
    var last = down.position
    var taken = down.isConsumed
    var time = down.uptimeMillis
    while (true) {
      val e = awaitPointerEvent()
      time = e.changes[0].uptimeMillis
      // By the pen.
      if (e.changes.any { it.isConsumed }) taken = true
      if (e.changes.count { it.pressed } >= 2) {
        two = true
        if (zoom != null) {
          val pan = e.calculatePan()
          zoom.pinch(e.calculateZoom(), e.calculateCentroid())
          zoom.pan(pan.x, pan.y)
          e.changes.forEach { it.consume() }
        }
      } else {
        val c = e.changes.firstOrNull { it.id == down.id } ?: e.changes[0]
        val way = c.position - down.position
        if (!moved && way.getDistance() > slop) {
          moved = true
          mine = two || zoom?.moves(way.x, way.y) == true
        }
        if (moved && mine && !taken && zoom != null) {
          val d = c.position - c.previousPosition
          zoom.pan(d.x, d.y)
          c.consume()
        }
        last = c.position
      }
      if (e.changes.none { it.pressed }) break
    }
    when {
      two || mine || taken -> Unit
      moved -> swipe(last - down.position)
      time - down.uptimeMillis < viewConfiguration.longPressTimeoutMillis -> tap(down.position)
    }
  }
}

@Composable
private fun Paged(
  store: PageStore, desk: Desk, all: List<Leaf>, at: Int, mode: String, prefs: ReaderPrefs, filter: ColorFilter?, ink: Color, turner: Turner,
  tapped: (Offset) -> Boolean, menu: () -> Unit, back: () -> Unit, forward: () -> Unit, end: @Composable () -> Unit, seen: (Int, Boolean) -> Unit,
) {
  val scope = rememberCoroutineScope()
  val view = LocalView.current
  fun leafOf(n: Int) = all.indexOfFirst { n in it.pages }.coerceAtLeast(0)
  val pager = rememberPagerState(leafOf(at)) { all.size + 1 }
  val zooms = remember(all, mode) { HashMap<Int, Zoom>() }
  fun zoomAt(i: Int) = zooms.getOrPut(i) { Zoom() }
  // A page found to be wide moves the ones after it: the person stays at theirs.
  val before = remember { arrayOf(all) }
  LaunchedEffect(all) {
    if (before[0] !== all) {
      before[0] = all
      if (pager.currentPage < all.size || at < store.count - 1) pager.scrollToPage(leafOf(at))
    }
  }
  val says by rememberUpdatedState(seen)
  LaunchedEffect(pager, all) {
    snapshotFlow { pager.settledPage }.collect { i -> all.getOrNull(i)?.let { says(it.pages.last(), false) } ?: says(store.count - 1, true) }
  }
  val go by rememberUpdatedState { i: Int ->
    scope.launch { if (prefs.animate && !Eink.on && abs(i - pager.currentPage) == 1) pager.animateScrollToPage(i) else pager.scrollToPage(i) }
    Unit
  }
  val turn = { way: Int ->
    val i = pager.targetPage
    when {
      i < all.size && zoomAt(i).step(way) -> if (Eink.on) Eink.turned(view) else Unit
      i + way < 0 -> back()
      i + way > all.size -> forward()
      else -> {
        if (way < 0) zoomAt(i - 1).foot()
        go(i + way)
      }
    }
  }
  turner.turn = turn
  turner.goTo = { go(leafOf(it)) }
  Refreshes(pager, prefs.refresh) { i -> all.getOrNull(i)?.pages.orEmpty().all { store.pages[it] is PageState.Ready } }

  var waits by remember { mutableStateOf<Job?>(null) }
  val sign = if (mode == "rtl") 1 else -1
  val content: @Composable (Int) -> Unit = { i ->
    val leaf = all.getOrNull(i)
    val zoom = zoomAt(i)
    val fingers = Modifier.fillMaxSize().clipToBounds().fingers(zoom, zoom.takeIf { leaf != null }, { where ->
      val second = waits?.isActive == true
      waits?.cancel()
      if (second && !Eink.on) {
        zoom.toggle(where)
      } else if (tapped(where)) {
        // The middle waits a moment for a second tap, which makes the page larger; the sides turn at once.
        if (Eink.on) menu() else waits = scope.launch { delay(230); menu() }
      }
    }) { way ->
      val along = if (mode == "vertical") -way.y else way.x * sign
      val across = if (mode == "vertical") way.x else way.y
      val far = abs(along) > view.width / 12 && abs(along) > abs(across)
      // On e-ink a page is there at once instead of sliding in. Else the pager slides, and only the last one goes on.
      if (far && Eink.on) turn(if (along > 0) 1 else -1) else if (far && leaf == null && along > 0) forward()
    }
    Box(fingers) { if (leaf == null) end() else LeafView(store, desk, leaf, i == pager.settledPage, zoom, mode == "rtl", prefs, filter, ink) }
  }
  if (mode == "vertical") {
    VerticalPager(pager, Modifier.fillMaxSize(), beyondViewportPageCount = 1, userScrollEnabled = !Eink.on) { content(it) }
  } else {
    HorizontalPager(pager, Modifier.fillMaxSize(), beyondViewportPageCount = 1, reverseLayout = mode == "rtl", userScrollEnabled = !Eink.on) { content(it) }
  }
}

/** On e-ink, a calm refresh once a turned page is drawn: after each, or each few. */
@Composable
private fun Refreshes(pager: PagerState, every: Int, ready: (Int) -> Boolean) {
  if (!Eink.on) return
  val view = LocalView.current
  val turns = remember { intArrayOf(0) }
  val there by remember(pager) { derivedStateOf { pager.settledPage.takeIf { ready(it) } } }
  LaunchedEffect(there) { if (there != null && refreshes(++turns[0], every)) Eink.turned(view) }
}

@Composable
private fun LeafView(store: PageStore, desk: Desk, leaf: Leaf, current: Boolean, zoom: Zoom, rtl: Boolean, prefs: ReaderPrefs, filter: ColorFilter?, ink: Color) {
  LaunchedEffect(store, leaf) { leaf.pages.forEach(store::want) }
  val states = leaf.pages.map { store.pages[it] }
  val failed = leaf.pages.filter { store.pages[it] is PageState.Failed }
  if (failed.isNotEmpty()) return PageFailed(ink) { failed.forEach(store::again) }
  val images = states.map { (it as? PageState.Ready)?.image ?: return Waiting(colour = ink) }
  val half = leaf.half
  val shape = images.sumOf { it.width.toDouble() / it.height }.toFloat() / if (half != null) 2 else 1
  val shapes = images.map { it.width.toFloat() / it.height }
  fun where() = zoom.rect.let { (from, all) -> onScreen(leaf, shapes, from, all, rtl) }
  var place by remember { mutableStateOf<Rect?>(null) }
  if (current && desk.on) {
    // The page gone from the screen, or another in its place: a BOOX must stop drawing until that is there.
    DisposableEffect(leaf, images) { onDispose { desk.area = null } }
    LaunchedEffect(leaf, images) {
      // The new page often lies just where the old one did.
      desk.changed++
      snapshotFlow { place to where() }.collect { (box, pages) ->
        val all = pages.map { Rect(it.at, it.size) }
        desk.pageWidth = pages[0].size.width
        desk.corner = pages[0].at
        desk.area = box?.let { b ->
          Rect(all.minOf { it.left }, all.minOf { it.top }, all.maxOf { it.right }, all.maxOf { it.bottom }).translate(b.topLeft).intersect(b)
        }
      }
    }
  }
  // Under its bar while it is written on.
  val room = Modifier.fillMaxSize().padding(top = if (desk.on) DESK_BAR else 0.dp)
  Canvas(room.written(desk, leaf to shapes, ::where).onGloballyPositioned { place = it.boundsInRoot() }.semantics { contentDescription = "Page " + leaf.pages.joinToString(" and ") { "${it + 1}" } }) {
    zoom.lay(size, shape, prefs.fit == "width")
    val (from, all) = zoom.rect
    if (half != null) {
      val image = images[0]
      // The half read first: the right one from right to left.
      val right = (half == 0) == rtl
      piece(image, IntOffset(if (right) image.width - image.width / 2 else 0, 0), IntSize(image.width / 2, image.height), from, all, filter)
    } else {
      var x = from.x
      for (image in if (rtl) images.reversed() else images) {
        val w = all.height * image.width / image.height
        piece(image, IntOffset.Zero, IntSize(image.width, image.height), Offset(x, from.y), Size(w, all.height), filter)
        x += w
      }
    }
  }
  Ink(desk, leaf.pages, room) { where() }
}

private fun DrawScope.piece(image: ImageBitmap, from: IntOffset, part: IntSize, to: Offset, size: Size, filter: ColorFilter?) = drawImage(
  image, from, part, IntOffset(to.x.roundToInt(), to.y.roundToInt()), IntSize(size.width.roundToInt(), size.height.roundToInt()),
  colorFilter = filter, filterQuality = FilterQuality.High,
)

@Composable
private fun PageFailed(ink: Color, again: () -> Unit) = Column(Modifier.fillMaxSize(), Arrangement.spacedBy(12.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
  Text("This page didn’t come.", color = ink)
  Push("Try again", main = true, pic = Pic.REFRESH, onClick = again)
}

@Composable
private fun Strip(
  store: PageStore, desk: Desk, at: Int, gaps: Boolean, prefs: ReaderPrefs, filter: ColorFilter?, ink: Color, turner: Turner,
  tapped: (Offset) -> Boolean, menu: () -> Unit, back: () -> Unit, forward: () -> Unit, end: @Composable () -> Unit, seen: (Int, Boolean) -> Unit,
) {
  val scope = rememberCoroutineScope()
  val view = LocalView.current
  val list = rememberLazyListState(at)
  val says by rememberUpdatedState(seen)
  LaunchedEffect(list) {
    snapshotFlow {
      val seenNow = list.layoutInfo.visibleItemsInfo
      val foot = list.layoutInfo.viewportEndOffset
      // The page across the middle of the screen; the end only once it is well in.
      val page = seenNow.lastOrNull { it.offset <= foot / 2 }?.index ?: list.firstVisibleItemIndex
      val ended = seenNow.any { it.index == store.count && it.offset < foot * 3 / 4 }
      page.coerceAtMost(store.count - 1) to ended
    }.collect { (n, e) -> says(n, e) }
  }
  val turns = remember { intArrayOf(0) }
  turner.turn = { way ->
    if (way < 0 && !list.canScrollBackward) back() else if (way > 0 && !list.canScrollForward) forward() else {
      scope.launch {
        val by = way * list.layoutInfo.viewportSize.height * 0.85f
        if (prefs.animate && !Eink.on) list.animateScrollBy(by) else list.scroll { scrollBy(by) }
        if (refreshes(++turns[0], prefs.refresh)) Eink.turned(view)
      }
    }
  }
  turner.goTo = { scope.launch { list.scrollToItem(it) } }
  LaunchedEffect(list) {
    var moved = false
    snapshotFlow { list.isScrollInProgress }.collect {
      if (moved || it) Eink.moving(view, it)
      desk.moving = it
      moved = true
    }
  }
  var scale by remember { mutableFloatStateOf(1f) }
  var x by remember { mutableFloatStateOf(0f) }
  val side = prefs.margin / 100f
  BoxWithConstraints(
    Modifier.fillMaxSize().clipToBounds().pointerInput(Unit) {
      awaitEachGesture {
        awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        do {
          val e = awaitPointerEvent(PointerEventPass.Initial)
          val two = e.changes.count { it.pressed } >= 2
          if (two) scale = (scale * e.calculateZoom()).coerceIn(1f, 4f)
          if (two || scale > 1f) x = (x + e.calculatePan().x).coerceIn(-size.width * (scale - 1) / 2, size.width * (scale - 1) / 2)
          if (two) e.changes.forEach { it.consume() }
        } while (e.changes.any { it.pressed })
      }
    }.fingers(Unit, null, { where -> if (tapped(where)) menu() }, {}),
  ) {
    val high = maxHeight
    val (wide, tall) = constraints.maxWidth to constraints.maxHeight
    val bar = with(LocalDensity.current) { DESK_BAR.toPx() }
    LaunchedEffect(desk.on, wide, tall, scale) {
      desk.pageWidth = wide * scale * (1 - 2 * side)
      desk.area = Rect(0f, bar, wide.toFloat(), tall.toFloat())
    }
    LazyColumn(
      Modifier.fillMaxSize().graphicsLayer { scaleX = scale; scaleY = scale; translationX = x }, list,
      contentPadding = PaddingValues(top = if (desk.on) DESK_BAR else 0.dp),
      verticalArrangement = Arrangement.spacedBy(if (gaps) 12.dp else 0.dp), flingBehavior = calmFling(),
    ) {
      items(store.count) { n ->
        LaunchedEffect(store, n) { store.want(n) }
        val shape = store.shapes[n] ?: 0.7f
        Box(Modifier.fillMaxWidth().padding(horizontal = (this@BoxWithConstraints.maxWidth * side)).aspectRatio(shape)) {
          when (val p = store.pages[n]) {
            is PageState.Ready -> {
              var size by remember { mutableStateOf(Size.Zero) }
              Canvas(Modifier.fillMaxSize().onSizeChanged { size = it.toSize() }.written(desk, n) { listOf(OnScreen(n, Offset.Zero, size)) }.semantics { contentDescription = "Page ${n + 1}" }) {
              piece(p.image, IntOffset.Zero, IntSize(p.image.width, p.image.height), Offset.Zero, Size(this.size.width, kotlin.math.ceil(this.size.height)), filter)
              }
              Ink(desk, listOf(n), Modifier.fillMaxSize()) { listOf(OnScreen(n, Offset.Zero, this.size)) }
            }
            is PageState.Failed -> PageFailed(ink) { store.again(n) }
            else -> Waiting(colour = ink)
          }
        }
      }
      item { Box(Modifier.fillMaxWidth().padding(vertical = 24.dp).height(high * 0.8f)) { end() } }
    }
  }
}

@Composable
private fun ReaderSettings(mode: String, p: ReaderPrefs, close: () -> Unit, set: (ReaderPrefs) -> Unit, setMode: (String) -> Unit) {
  val app = app
  val strip = mode == "webtoon" || mode == "gaps"
  Sheet(close, "Reader") {
    Choice("This series reads", MODES, mode) { setMode(it) }
    if (!strip) {
      Choice("A page fills", listOf("screen" to "The screen", "width" to "Its width"), p.fit) { set(p.copy(fit = it)) }
      Choice("Two pages side by side", listOf("auto" to "On a wide screen", "on" to "Always", "off" to "Never"), p.spread) { set(p.copy(spread = it)) }
      Toggle("The first page alone", p.coverAlone, "So that the pairs are the book’s") { set(p.copy(coverAlone = it)) }
      Toggle("Cut wide pages in two", p.split, "When one page is shown at a time") { set(p.copy(split = it)) }
    } else {
      Amount("Empty sides", p.margin, 0..30, 5) { set(p.copy(margin = it)) }
    }
    Choice("Taps", listOf("auto" to "Automatic", "rl" to "Sides", "l" to "L", "kindle" to "Kindle", "edge" to "Edges", "off" to "Off"), p.taps) { set(p.copy(taps = it)) }
    Toggle("Swap the sides", p.mirror) { set(p.copy(mirror = it)) }
    Toggle("Volume keys turn pages", p.volumeKeys) { set(p.copy(volumeKeys = it)) }
    if (Eink.on) {
      Label("E-ink")
      Choice("Refresh", listOf(1 to "Every page", 3 to "Every 3", 6 to "Every 6", 0 to "Never"), p.refresh) { set(p.copy(refresh = it)) }
      Small("A calm refresh takes the ghosts of the last page away without a black flash.", Modifier.padding(horizontal = 16.dp), lines = 3)
    }
    Label("Picture")
    Choice("Behind the page", listOf("black" to "Black", "grey" to "Grey", "white" to "White"), p.ground) { set(p.copy(ground = it)) }
    Toggle("Cut empty margins", p.crop, "The server does it, so not on chapters kept here") { set(p.copy(crop = it)) }
    Amount("Contrast", p.contrast, 50..200, 10) { set(p.copy(contrast = it)) }
    if (!p.grey) Amount("Colour", p.colour, 0..250, 10) { set(p.copy(colour = it)) }
    Amount("Brightness", p.brightness, 20..150, 10) { set(p.copy(brightness = it)) }
    Toggle("Grey", p.grey) { set(p.copy(grey = it)) }
    Toggle("Inverted", p.invert) { set(p.copy(invert = it)) }
    Label("Also")
    if (!Eink.on) Toggle("Pages slide", p.animate) { set(p.copy(animate = it)) }
    Toggle("Page number", p.number) { set(p.copy(number = it)) }
    Toggle("Keep the screen on", p.awake) { set(p.copy(awake = it)) }
    Toggle("Incognito", app.prefs.incognito, "Your place is kept, History stays as it is") { app.prefs.incognito = it }
    if (p.mode != mode) Push("Read every new series this way", Modifier.fillMaxWidth().padding(16.dp)) { set(p.copy(mode = mode)) }
  }
}
