package io.github.alneb.tankobon.ui

import android.os.SystemClock
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.VerticalPager
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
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
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.layout.ContentScale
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
import coil3.compose.AsyncImage
import io.github.alneb.tankobon.App
import io.github.alneb.tankobon.Chapter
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
import io.github.alneb.tankobon.missing
import io.github.alneb.tankobon.now
import io.github.alneb.tankobon.refreshes
import io.github.alneb.tankobon.shown
import io.github.alneb.tankobon.tapAt
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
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
  var goTo: (Part, Int) -> Unit = { _, _ -> }
}

/** What was read since the reader was opened, over all its chapters. */
private class Sitting(private val app: App, private val reel: Reel, private val spot: Spot.Read) {
  // Reading time: a page that lies open for longer than three minutes was left open.
  private var since = System.currentTimeMillis()
  private var seconds = 0
  private var last: Triple<Long, Int, Boolean>? = null
  private val done = LinkedHashSet<Long>()

  fun awake() {
    since = System.currentTimeMillis()
  }

  fun save(part: Part, at: Int, read: Boolean) {
    val t = System.currentTimeMillis()
    seconds += ((t - since) / 1000).coerceIn(0, 180).toInt()
    since = t
    // Only a note was looked at: the place in the chapter stays.
    if (last == null && spot.page == at && spot.chapter == part.id) return
    val new = Triple(part.id, at, read)
    if (last == new && seconds < 5) return
    last = new
    if (read) done += part.id
    val place = Place(reel.series.series.id, at, read, seconds, now(), app.prefs.incognito)
    seconds = 0
    app.scope.launch { app.reading.save(part.id, place) }
  }

  fun close() {
    app.scope.launch {
      // Only now: until here their pages were on the screen.
      done.forEach { app.offline.finished(reel.series, it) }
      app.changes.value++
    }
  }
}

@Composable
fun ReaderScreen(nav: Nav, spot: Spot.Read) {
  val app = app
  val context = LocalContext.current
  val view = LocalView.current
  val scope = rememberCoroutineScope()
  // The spot follows the person from chapter to chapter; this is where they came in.
  val first = remember { spot }
  val series = rememberAnswer(first.series, kept = { app.net.kept<SeriesPage>("/api/series/${first.series}") }) { app.series(first.series) }
  var reel by remember { mutableStateOf<Reel?>(null) }
  var error by remember { mutableStateOf<String?>(null) }
  var round by remember { mutableIntStateOf(0) }
  val page = series.value
  val chapter = page?.chapters?.find { it.id == first.chapter }
  LaunchedEffect(chapter != null, round) {
    if (page == null || chapter == null || reel != null) return@LaunchedEffect
    error = null
    error = troubleOf {
      val new = Reel(app, context, scope, Pen(app, view), page)
      val part = new.part(chapter)
      if (part.count == 0) throw IllegalArgumentException("This chapter has no pages.")
      new.parts += part
      reel = new
    }
  }
  val ready = reel
  if (page == null || ready == null) {
    val why = error ?: series.error?.takeIf { page == null } ?: if (page != null && chapter == null && !series.loading) "This chapter is no longer there." else null
    Column(Modifier.fillMaxSize()) {
      Bar(chapter?.name.orEmpty(), nav::back)
      if (why != null) Empty(why, "Try again") { series.again(); round++ } else Waiting()
    }
    return
  }
  SideEffect { ready.series = page }
  Reader(nav, page, ready, first) { series.value = it }
}

@Composable
private fun Reader(nav: Nav, page: SeriesPage, reel: Reel, spot: Spot.Read, changed: (SeriesPage) -> Unit) {
  val app = app
  val view = LocalView.current
  val activity = LocalActivity.current
  val prefs = app.prefs.reader
  val pen = reel.pen
  var part by remember { mutableStateOf(reel.parts.first { it.id == spot.chapter }) }
  val start = remember {
    val last = part.count - 1
    val known = part.chapter.at(app.reading.places.value[part.id])
    spot.page?.coerceIn(0, last) ?: if (spot.end) last else if (known.read) 0 else known.lastPage.coerceIn(0, last)
  }
  var at by rememberSaveable { mutableIntStateOf(start) }
  var atEnd by remember { mutableStateOf(false) }
  var bars by rememberSaveable { mutableStateOf(false) }
  var settings by rememberSaveable { mutableStateOf(false) }
  var guessed by rememberSaveable { mutableStateOf<String?>(null) }
  // The chapter just come into: its name is shown for a moment.
  var entered by remember { mutableStateOf<Long?>(null) }
  val own = modeOf(page.series.readerOptions)
  val mode = own ?: guessed ?: prefs.mode
  val strip = mode == "webtoon" || mode == "gaps"
  val turner = remember { Turner() }
  val sitting = remember { Sitting(app, reel, spot) }
  val chapter = page.chapters.find { it.id == part.id } ?: part.chapter
  val next = remember(page, part) { reel.next(part.id) }
  val previous = remember(page, part) { reel.previous(part.id) }

  fun save() = sitting.save(part, at, at >= part.count - 1 || atEnd)
  fun open(c: Chapter) {
    val there = reel.parts.find { it.id == c.id }
    if (there != null) turner.goTo(there, 0) else nav.swap(Spot.Read(page.series.id, c.id))
  }

  /** The person is here now. */
  fun seen(s: Shown, ended: Boolean) {
    if (s.part !== part) {
      val on = reel.parts.indexOf(s.part) > reel.parts.indexOf(part)
      // A quick scroll can pass over the last page.
      if (on && at >= part.count - 2) sitting.save(part, part.count - 1, true) else save()
      part = s.part
      entered = s.part.id
      nav.follow(spot.copy(chapter = s.part.id, end = false, page = null))
    } else if (at != s.page && Eink.on) {
      entered = null
    }
    at = s.page
    atEnd = ended
    if (s.kind == Shown.Kind.END) reel.stopAt(s.part.id)
  }

  LaunchedEffect(part, at, atEnd) {
    if (at < part.count - 1 && !atEnd) delay(2_000)
    save()
  }
  LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { save() }
  LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { sitting.awake() }
  DisposableEffect(Unit) {
    onDispose {
      save()
      sitting.close()
    }
  }
  // On e-ink it goes with the next turn: one change of the screen less.
  LaunchedEffect(entered) {
    if (entered != null && !Eink.on) {
      delay(2_200)
      entered = null
    }
  }

  // The chapters on both sides, before they are needed. The one before only near this one's beginning.
  LaunchedEffect(part, page) {
    if (reel.next(part.id)?.id !in reel.failed) reel.joinNext(part.id)
  }
  val early = at < 3
  LaunchedEffect(part, early) { if (early) reel.joinPrevious(part.id) }
  LaunchedEffect(pen.on) { reel.parts.forEach { it.store?.showWhole(pen.on) } }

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
  BackCloses(pen.on) { pen.on = false }
  // What the bars, the settings or the pen's bar leave behind.
  val lies = bars || settings || pen.on
  val lay = remember { booleanArrayOf(false) }
  LaunchedEffect(lies) { if (lay[0] && !lies) Eink.turned(view); lay[0] = lies }
  QuickLine(pen)

  val ground = when (prefs.ground) {
    "white" -> Color.White
    "grey" -> Color(0xff7f7f7f)
    else -> Color.Black
  }
  val ink = if (prefs.ground == "black") Color.White else Color.Black
  val filter = remember(prefs) { pageColours(prefs)?.let { ColorFilter.colorMatrix(it) } }

  // Left is left here, also where the language runs the other way.
  CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
    BoxWithConstraints(Modifier.fillMaxSize().background(ground)) {
      val (w, h) = constraints.maxWidth to constraints.maxHeight
      remember(w, h, prefs.crop, strip) { Lay(w, h, prefs.crop, strip).also(reel::lay) }
      LaunchedEffect(part, at, reel.parts.size, part.store) { reel.near(part, at) }
      LaunchedEffect(reel) { reel.fetch { part to at } }
      // Nobody said how this series is read, and its pages are strips.
      LaunchedEffect(reel) {
        snapshotFlow { reel.parts.sumOf { p -> p.store?.shapes.orEmpty().values.count { it < 0.4f } } }
          .collect { if (it >= 2 && own == null && !strip) guessed = "webtoon" }
      }

      /** Whether the tap was for the bars; any other is done here. */
      fun tapped(where: Offset): Boolean {
        if (bars) {
          bars = false
          return false
        }
        // The hand that writes touches too: only a swipe turns now.
        if (pen.on) return false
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

      /** Past the first or last page there is: the chapter beyond comes, or there is none. */
      fun past(way: Int) {
        val beyond = if (way > 0) reel.next(part.id) else reel.previous(part.id)
        if (beyond == null) {
          app.said.value = if (way > 0) "This is the last chapter." else "This is the first chapter."
          return
        }
        val failed = beyond.id in reel.failed
        app.said.value = if (failed) "${beyond.name} did not come. Asking again." else "${beyond.name} is on its way."
        if (failed) app.scope.launch { if (way > 0) reel.joinNext(part.id) else reel.joinPrevious(part.id) }
      }
      val end: @Composable (Part) -> Unit = { p ->
        val then = remember(page, p) { reel.next(p.id) }
        End(p.chapter, then, then?.let { reel.failed[it.id] }, ink, nav::back) {
          if (then != null && reel.parts.any { it.id == then.id }) open(then) else past(1)
        }
      }
      val menu = { on: Boolean -> bars = on }

      if (strip) {
        Strip(reel, part, at, mode == "gaps", prefs, filter, ink, turner, ::tapped, menu, ::past, end, ::seen)
      } else {
        val spread = mode != "vertical" && (prefs.spread == "on" || (prefs.spread == "auto" && w > h))
        val all by remember(reel, spread, prefs.coverAlone, prefs.split, prefs.stop) { derivedStateOf { reel.paged(spread, prefs.coverAlone, prefs.split, prefs.stop) } }
        Paged(reel, all, part, at, mode, prefs, filter, ink, turner, ::tapped, menu, ::past, end, ::seen)
      }

      if (prefs.number && !bars) {
        Text(
          "${at + 1} / ${part.count}", Modifier.align(Alignment.BottomCenter).padding(bottom = 4.dp).background(ground.copy(alpha = 0.7f)).padding(horizontal = 6.dp),
          color = ink, fontFamily = Mono, fontSize = 11.sp,
        )
      }
      // A strip has the name between its pages.
      Sliding(entered == part.id && !strip && !bars && !pen.on, -1, Modifier.align(Alignment.TopCenter)) {
        Text(
          chapter.name, Modifier.padding(top = 40.dp, start = 24.dp, end = 24.dp).background(colours.ink, RoundedCornerShape(4.dp)).padding(horizontal = 14.dp, vertical = 8.dp),
          color = colours.panel, fontSize = 14.sp, textAlign = TextAlign.Center,
        )
      }
      if (pen.on) DeskBar(part.desk, at, Modifier.align(Alignment.TopCenter))
      Sliding(bars, -1, Modifier.align(Alignment.TopCenter)) {
        Bar(page.series.title, nav::back, chapter.name) {
          if (app.hasPen) PicButton(Pic.PEN, "Write on the page") { bars = false; pen.on = true }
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
      Sliding(bars, 1, Modifier.align(Alignment.BottomCenter)) {
        Column(Modifier.background(colours.panel).navigationBarsPadding()) {
          Rule()
          Row(Modifier.padding(horizontal = 4.dp, vertical = 4.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
            // On the side they lie on: right to left, the next chapter is on the left.
            val sides = if (mode == "rtl") next to previous else previous to next
            Beside(sides.first, sides.first === next, Pic.BACK, ::open)
            PageSlider(part, at, mode == "rtl", Modifier.weight(1f)) { turner.goTo(part, it) }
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

/** In from the upper (-1) or lower (1) edge, and out again; on e-ink simply there or not. */
@Composable
private fun Sliding(shown: Boolean, from: Int, modifier: Modifier, content: @Composable () -> Unit) {
  if (Eink.on) {
    if (shown) Box(modifier) { content() }
    return
  }
  AnimatedVisibility(
    shown, modifier, enter = slideInVertically(tween(180)) { from * it } + fadeIn(tween(120)), exit = slideOutVertically(tween(150)) { from * it } + fadeOut(tween(150)),
  ) { content() }
}

@Composable
private fun Beside(c: Chapter?, isNext: Boolean, pic: Pic, open: (Chapter) -> Unit) =
  PicButton(pic, if (isNext) "Next chapter" else "Chapter before", colour = if (c == null) colours.soft else null) { c?.let(open) }

@Composable
private fun PageSlider(part: Part, at: Int, fromRight: Boolean, modifier: Modifier, go: (Int) -> Unit) = Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
  val count = part.count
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
    var held by remember(part, at) { mutableFloatStateOf(at.toFloat()) }
    var moving by remember(part) { mutableStateOf(false) }
    // The page one would come to.
    val store = part.store
    if (moving && store != null) {
      val n = held.roundToInt()
      AsyncImage(remember(store, n) { store.small(n) }, null, Modifier.padding(vertical = 8.dp).height(200.dp).widthIn(max = 260.dp), contentScale = ContentScale.Fit)
    }
    Text("${held.roundToInt() + 1} / $count", color = colours.muted, fontFamily = Mono, fontSize = 12.sp)
    Slider(
      held, { held = it; moving = true }, Modifier.graphicsLayer { if (fromRight) scaleX = -1f }.semantics { contentDescription = "Page" },
      valueRange = 0f..(count - 1).toFloat(), onValueChangeFinished = { moving = false; go(held.roundToInt()) },
    )
  }
}

/** After the last page: what was finished, and what comes. */
@Composable
private fun End(chapter: Chapter, next: Chapter?, failed: String?, ink: Color, leave: () -> Unit, go: () -> Unit) = Column(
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
    if (failed != null) Text(failed, color = ink, fontSize = 13.sp, textAlign = TextAlign.Center)
    Push(if (failed != null) "Try again" else "Read on", main = true, pic = if (failed != null) Pic.REFRESH else Pic.PLAY, onClick = go)
  }
}

/** One finger: a tap, a page moved, or a swipe; two: larger and smaller. */
private fun Modifier.fingers(key: Any?, zoom: Zoom?, scope: CoroutineScope, tap: (Offset) -> Unit, swipe: (Offset) -> Unit) = pointerInput(key) {
  val speed = VelocityTracker()
  awaitEachGesture {
    val down = awaitFirstDown(requireUnconsumed = false)
    val slop = viewConfiguration.touchSlop
    var moved = false
    var two = false
    var mine = false
    var last = down.position
    var taken = down.isConsumed
    // A touch that stops the page is not a tap.
    val stops = zoom?.going?.isActive == true
    zoom?.going?.cancel()
    speed.resetTracking()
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
          speed.addPointerInputChange(c)
          c.consume()
        }
        last = c.position
      }
      if (e.changes.none { it.pressed }) break
    }
    when {
      mine && !two && !taken && zoom != null && !Eink.on -> speed.calculateVelocity().let { v -> zoom.going = scope.launch { zoom.glide(v) } }
      two || mine || taken || stops -> Unit
      moved -> swipe(last - down.position)
      time - down.uptimeMillis < viewConfiguration.longPressTimeoutMillis -> tap(down.position)
    }
  }
}

@Composable
private fun Paged(
  reel: Reel, all: List<Shown>, part: Part, at: Int, mode: String, prefs: ReaderPrefs, filter: ColorFilter?, ink: Color, turner: Turner,
  tapped: (Offset) -> Boolean, menu: (Boolean) -> Unit, past: (Int) -> Unit, end: @Composable (Part) -> Unit, seen: (Shown, Boolean) -> Unit,
) {
  val scope = rememberCoroutineScope()
  val view = LocalView.current
  val now by rememberUpdatedState(all)
  fun placeOf(p: Part, n: Int) = now.indexOfFirst { it.has(p.id, n) }.coerceAtLeast(0)
  // Not kept over a restart: which chapters lie around this one is then another matter.
  val pager = remember { PagerState(currentPage = placeOf(part, at)) { now.size } }
  val zooms = remember(mode) { HashMap<String, Zoom>() }
  fun zoomAt(i: Int) = zooms.getOrPut(now[i].key) { Zoom() }
  // A chapter that comes before this one, or a page found to be wide, moves what is after it: the person stays at theirs.
  val before = remember { arrayOf(all) }
  SideEffect {
    val old = before[0]
    if (old === all) return@SideEffect
    before[0] = all
    val was = old.getOrNull(pager.currentPage)
    val same = all.indexOfFirst { it.key == was?.key }
    val i = if (same >= 0) same else if (was?.kind == Shown.Kind.END) pager.currentPage else placeOf(part, at)
    if (i != pager.currentPage) pager.requestScrollToPage(i.coerceIn(0, all.lastIndex))
  }
  val says by rememberUpdatedState(seen)
  LaunchedEffect(pager) {
    snapshotFlow { now.getOrNull(pager.settledPage) }.collect { s -> if (s != null) says(s, s.kind == Shown.Kind.END) }
  }
  DisposableEffect(pager) {
    reel.moving = { pager.isScrollInProgress }
    reel.visible = { emptyList() }
    onDispose { reel.moving = { false } }
  }
  fun go(i: Int) {
    scope.launch { if (prefs.animate && !Eink.on && abs(i - pager.currentPage) == 1) pager.animateScrollToPage(i) else pager.scrollToPage(i) }
  }
  val turn = { way: Int ->
    val i = pager.targetPage.coerceIn(0, now.lastIndex)
    when {
      now[i].leaf != null && zoomAt(i).step(way) -> if (Eink.on) Eink.turned(view) else Unit
      i + way !in now.indices -> past(way)
      else -> {
        if (way < 0) zoomAt(i - 1).foot()
        go(i + way)
      }
    }
  }
  turner.turn = turn
  turner.goTo = { p, n -> go(placeOf(p, n)) }
  Refreshes(prefs.refresh) {
    now.getOrNull(pager.settledPage)?.takeIf { s -> s.leaf?.pages.orEmpty().all { s.part.store?.pages?.get(it) is PageState.Ready } }?.key
  }

  val shownAt = remember { longArrayOf(0) }
  // The gestures are set up once for a page; what they ask is as it is now.
  val taps by rememberUpdatedState(tapped)
  val turns by rememberUpdatedState(turn)
  val beyond by rememberUpdatedState(past)
  val sign = if (mode == "rtl") 1 else -1
  val content: @Composable (Int) -> Unit = content@{ i ->
    val s = all.getOrNull(i) ?: return@content
    val zoom = zooms.getOrPut(s.key) { Zoom() }
    val fingers = Modifier.fillMaxSize().clipToBounds().fingers(zoom, zoom.takeIf { s.leaf != null }, scope, { where ->
      val t = SystemClock.uptimeMillis()
      // The bars come at the first tap; a second one right after it was meant for the page.
      if (!Eink.on && s.leaf != null && t - shownAt[0] < DOUBLE_MS) {
        shownAt[0] = 0
        menu(false)
        zoom.going = scope.launch { zoom.toggle(where) }
      } else if (taps(where)) {
        shownAt[0] = t
        menu(true)
      }
    }) { way ->
      val along = if (mode == "vertical") -way.y else way.x * sign
      val across = if (mode == "vertical") way.x else way.y
      val far = abs(along) > view.width / 12 && abs(along) > abs(across)
      // On e-ink a page is there at once instead of sliding in. Else the pager slides, and only its ends ask for more.
      if (far && Eink.on) turns(if (along > 0) 1 else -1) else if (far && along > 0 && now.lastOrNull()?.key == s.key) beyond(1) else if (far && along < 0 && now.firstOrNull()?.key == s.key) beyond(-1)
    }
    Box(fingers) {
      val store = s.part.store
      if (s.leaf == null) end(s.part) else if (store == null) Waiting(colour = ink) else {
        LeafView(store, s.part.desk, s.leaf, i == pager.settledPage, zoom, mode == "rtl", prefs, filter, ink)
      }
    }
  }
  if (mode == "vertical") {
    VerticalPager(pager, Modifier.fillMaxSize(), beyondViewportPageCount = 1, userScrollEnabled = !Eink.on, key = { now.getOrNull(it)?.key ?: "$it" }) { content(it) }
  } else {
    HorizontalPager(
      pager, Modifier.fillMaxSize(), beyondViewportPageCount = 1, reverseLayout = mode == "rtl", userScrollEnabled = !Eink.on, key = { now.getOrNull(it)?.key ?: "$it" },
    ) { content(it) }
  }
}

/** Two taps within this are one double tap. */
private const val DOUBLE_MS = 300L

/** On e-ink, a calm refresh once a turned page is drawn: after each, or each few. `ready`: which one is there, once it is. */
@Composable
private fun Refreshes(every: Int, ready: () -> String?) {
  if (!Eink.on) return
  val view = LocalView.current
  val turns = remember { intArrayOf(0) }
  val now by rememberUpdatedState(ready)
  val there by remember { derivedStateOf { now() } }
  LaunchedEffect(there) { if (there != null && refreshes(++turns[0], every)) Eink.turned(view) }
}

@Composable
private fun LeafView(store: PageStore, desk: Desk, leaf: Leaf, current: Boolean, zoom: Zoom, rtl: Boolean, prefs: ReaderPrefs, filter: ColorFilter?, ink: Color) {
  LaunchedEffect(store, leaf, leaf.pages.any { it !in store.pages }) { leaf.pages.forEach(store::want) }
  val states = leaf.pages.map { store.pages[it] }
  val failed = leaf.pages.filter { store.pages[it] is PageState.Failed }
  if (failed.isNotEmpty()) return PageFailed(ink) { failed.forEach(store::again) }
  val images = states.map { (it as? PageState.Ready)?.image ?: return Waiting(colour = ink) }
  // Looked at closely: with all the detail there is, once the fingers rest.
  val close by remember(zoom) { derivedStateOf { zoom.scale > 1.4f } }
  LaunchedEffect(store, leaf, close && current) {
    if (close && current) {
      delay(250)
      leaf.pages.forEach { store.sharpen(it) }
    } else {
      store.dull(leaf.pages)
    }
  }
  val half = leaf.half
  val shape = images.sumOf { it.width.toDouble() / it.height }.toFloat() / if (half != null) 2 else 1
  val shapes = images.map { it.width.toFloat() / it.height }
  fun where() = zoom.rect.let { (from, all) -> onScreen(leaf, shapes, from, all, rtl) }
  var place by remember { mutableStateOf<Rect?>(null) }
  if (current && desk.pen.on) {
    // The page gone from the screen, or another in its place: a BOOX must stop drawing until that is there.
    DisposableEffect(leaf, images) { onDispose { desk.pen.area = null } }
    LaunchedEffect(leaf, images) {
      // The new page often lies just where the old one did.
      desk.pen.changed++
      snapshotFlow { place to where() }.collect { (box, pages) ->
        val all = pages.map { Rect(it.at, it.size) }
        desk.pen.pageWidth = pages[0].size.width
        desk.pen.corner = pages[0].at
        desk.pen.area = box?.let { b ->
          Rect(all.minOf { it.left }, all.minOf { it.top }, all.maxOf { it.right }, all.maxOf { it.bottom }).translate(b.topLeft).intersect(b)
        }
      }
    }
  }
  // Under its bar while it is written on.
  val room = Modifier.fillMaxSize().padding(top = if (desk.pen.on) DESK_BAR else 0.dp)
  Canvas(room.written(desk, leaf to shapes, ::where).onGloballyPositioned { place = it.boundsInRoot() }.semantics { contentDescription = "Page " + leaf.pages.joinToString(" and ") { "${it + 1}" } }) {
    zoom.lay(size, shape, prefs.fit == "width")
    val (from, all) = zoom.rect
    if (half != null) {
      val image = store.sharp[leaf.pages[0]] ?: images[0]
      // The half read first: the right one from right to left.
      val right = (half == 0) == rtl
      piece(image, IntOffset(if (right) image.width - image.width / 2 else 0, 0), IntSize(image.width / 2, image.height), from, all, filter)
    } else {
      var x = from.x
      for (k in if (rtl) images.indices.reversed() else images.indices) {
        val image = store.sharp[leaf.pages[k]] ?: images[k]
        val w = all.height * shapes[k]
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
  reel: Reel, part: Part, at: Int, gaps: Boolean, prefs: ReaderPrefs, filter: ColorFilter?, ink: Color, turner: Turner,
  tapped: (Offset) -> Boolean, menu: (Boolean) -> Unit, past: (Int) -> Unit, end: @Composable (Part) -> Unit, seen: (Shown, Boolean) -> Unit,
) {
  val scope = rememberCoroutineScope()
  val view = LocalView.current
  val pen = reel.pen
  val all by remember(reel) { derivedStateOf { reel.strip() } }
  fun placeOf(p: Part, n: Int) = all.indexOfFirst { it.has(p.id, n) }.coerceAtLeast(0)
  val list = remember { LazyListState(placeOf(part, at)) }
  // The chapter before came: the person stays where they are.
  val before = remember { arrayOf(all) }
  val shown = all
  SideEffect {
    val old = before[0]
    if (old === shown) return@SideEffect
    before[0] = shown
    val key = old.getOrNull(list.firstVisibleItemIndex)?.key
    val i = shown.indexOfFirst { it.key == key }
    if (i >= 0 && i != list.firstVisibleItemIndex) list.requestScrollToItem(i, list.firstVisibleItemScrollOffset)
  }
  val byKey by remember { derivedStateOf { all.associateBy { it.key } } }
  val says by rememberUpdatedState(seen)
  LaunchedEffect(list) {
    snapshotFlow {
      val info = list.layoutInfo
      val foot = info.viewportEndOffset
      // The page across the middle of the screen; the end only once it is well in.
      val middle = info.visibleItemsInfo.lastOrNull { it.offset <= foot / 2 } ?: info.visibleItemsInfo.firstOrNull()
      val last = info.visibleItemsInfo.lastOrNull()
      val ended = last != null && last.offset < foot * 3 / 4 && byKey[last.key]?.kind == Shown.Kind.END
      byKey[middle?.key] to ended
    }.collect { (s, e) -> if (s != null) says(s, e) }
  }
  DisposableEffect(list) {
    reel.moving = { list.isScrollInProgress }
    reel.visible = { list.layoutInfo.visibleItemsInfo.mapNotNull { v -> byKey[v.key]?.takeIf { it.leaf != null }?.let { it.part to it.page } } }
    onDispose {
      reel.moving = { false }
      reel.visible = { emptyList() }
    }
  }
  val turns = remember { intArrayOf(0) }
  turner.turn = { way ->
    if ((way < 0 && !list.canScrollBackward) || (way > 0 && !list.canScrollForward)) past(way) else {
      scope.launch {
        val by = way * list.layoutInfo.viewportSize.height * 0.85f
        if (prefs.animate && !Eink.on) list.animateScrollBy(by) else list.scroll { scrollBy(by) }
        if (refreshes(++turns[0], prefs.refresh)) Eink.turned(view)
      }
    }
  }
  turner.goTo = { p, n -> scope.launch { list.scrollToItem(placeOf(p, n)) } }
  LaunchedEffect(list) {
    var moved = false
    snapshotFlow { list.isScrollInProgress }.collect {
      if (moved || it) Eink.moving(view, it)
      pen.moving = it
      moved = true
    }
  }
  // The gesture is set up once and outlives a change of the settings.
  val taps by rememberUpdatedState(tapped)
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
    }.fingers(Unit, null, scope, { where -> if (taps(where)) menu(true) }, {}),
  ) {
    val high = maxHeight
    val (wide, tall) = constraints.maxWidth to constraints.maxHeight
    val bar = with(LocalDensity.current) { DESK_BAR.toPx() }
    LaunchedEffect(pen.on, wide, tall, scale) {
      pen.pageWidth = wide * scale * (1 - 2 * side)
      pen.area = Rect(0f, bar, wide.toFloat(), tall.toFloat())
    }
    LazyColumn(
      Modifier.fillMaxSize().graphicsLayer { scaleX = scale; scaleY = scale; translationX = x }, list,
      contentPadding = PaddingValues(top = if (pen.on) DESK_BAR else 0.dp),
      verticalArrangement = Arrangement.spacedBy(if (gaps) 12.dp else 0.dp), flingBehavior = calmFling(),
    ) {
      items(shown, { it.key }) { s ->
        if (s.kind == Shown.Kind.END) return@items Box(Modifier.fillMaxWidth().padding(vertical = 24.dp).height(high * 0.8f)) { end(s.part) }
        if (s.kind == Shown.Kind.BEGIN) return@items Begins(s.part.chapter, ink)
        val n = s.page
        val desk = s.part.desk
        val store = s.part.store ?: return@items
        LaunchedEffect(store, n, n in store.pages) { store.want(n) }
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
    }
  }
}

/** Where the next chapter begins, in a strip. */
@Composable
private fun Begins(chapter: Chapter, ink: Color) = Text(
  chapter.name, Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 40.dp), color = ink, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center,
)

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
    if (!strip) Toggle("Stop between chapters", p.stop, "Else the next one follows by itself") { set(p.copy(stop = it)) }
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
