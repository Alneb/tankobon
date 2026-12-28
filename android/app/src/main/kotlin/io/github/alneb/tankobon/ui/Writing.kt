package io.github.alneb.tankobon.ui

import android.view.View
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.changedToDownIgnoreConsumed
import androidx.compose.ui.input.pointer.isPrimaryPressed
import androidx.compose.ui.input.pointer.isSecondaryPressed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.alneb.tankobon.App
import io.github.alneb.tankobon.Chapter
import io.github.alneb.tankobon.ChapterNotes
import io.github.alneb.tankobon.Eink
import io.github.alneb.tankobon.Leaf
import io.github.alneb.tankobon.SeriesPage
import io.github.alneb.tankobon.Stroke
import io.github.alneb.tankobon.WHOLE
import io.github.alneb.tankobon.touched
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import org.openink.screen.EinkScreen

/** Black, red, blue. */
private val INKS = listOf(0xff111111.toInt() to "Black", 0xffc62828.toInt() to "Red", 0xff1d4ed8.toInt() to "Blue")

/** Of the page's width. */
private val WIDTHS = listOf(20, 40, 80)

/** The bar over a page being written on. */
val DESK_BAR = 57.dp

/** A whole page where it lies on the screen, also where only a part of it is seen. */
data class OnScreen(val page: Int, val at: Offset, val size: Size) {
  /** The point in ten-thousandths of the page, kept on it. */
  fun x(p: Offset) = ((p.x - at.x) / size.width * WHOLE).roundToInt().coerceIn(0, WHOLE)
  fun y(p: Offset) = ((p.y - at.y) / size.height * WHOLE).roundToInt().coerceIn(0, WHOLE)
}

/** The pages of a leaf drawn at `from`, `all` large; `shapes` are their widths over heights. */
fun onScreen(leaf: Leaf, shapes: List<Float>, from: Offset, all: Size, rtl: Boolean): List<OnScreen> {
  if (leaf.half != null) {
    // The half read first: the right one from right to left.
    val right = (leaf.half == 0) == rtl
    return listOf(OnScreen(leaf.pages[0], Offset(from.x - if (right) all.width else 0f, from.y), Size(all.width * 2, all.height)))
  }
  var x = from.x
  val out = leaf.pages.zip(shapes).let { if (rtl) it.reversed() else it }.map { (n, shape) ->
    OnScreen(n, Offset(x, from.y), Size(all.height * shape, all.height)).also { x += it.size.width }
  }
  return out
}

/** The pen, the same over all chapters in the reader. */
class Pen(private val app: App, private val view: View) {
  /** The pages are written on now, not turned by a tap. */
  var on by mutableStateOf(false)
  var erasing by mutableStateOf(false)

  /** Where it can write, in the window; where the page lies there, and how wide it is. */
  var area by mutableStateOf<Rect?>(null)
  var corner by mutableStateOf(Offset.Zero)
  var pageWidth by mutableStateOf(0f)

  /** Goes up when the picture changed otherwise than by the pen's own line, which the BOOX must be told. */
  var changed by mutableIntStateOf(0)
  var moving by mutableStateOf(false)
  /** The line the e-ink screen draws by itself; null where it cannot, which may change once the ROM's service has answered. */
  val quick: org.openink.screen.QuickLine? get() = line ?: if (Eink.on) EinkScreen.get(view.context).line(view)?.also { line = it } else null
  private var line: org.openink.screen.QuickLine? = null

  /** When it was last near: a hand lies on the screen then. */
  var nearAt = Long.MIN_VALUE / 2

  private val prefs get() = app.prefs.reader
  val colour get() = prefs.penColour ?: INKS[0].first
  val width get() = prefs.penWidth

  /** Whether a finger writes as well. Not where there is a pen, unless the person wants it. */
  val fingers get() = prefs.fingerWrites ?: !app.hasPen

  fun use(ink: Int = colour, wide: Int = width) {
    erasing = false
    app.prefs.reader = prefs.copy(penColour = ink, penWidth = wide)
  }

  fun useFingers(yes: Boolean) {
    app.prefs.reader = prefs.copy(fingerWrites = yes)
  }
}

/** The notes on a chapter's pages. */
class Desk(private val app: App, private val series: SeriesPage, private val chapter: Chapter, val pen: Pen) {
  var pages by mutableStateOf(app.notes.all.value[chapter.id]?.pages.orEmpty())
    private set

  /** The line being drawn: its page and points. */
  private var lineOn: Int? = null
  private val points = ArrayList<Int>()
  private var drawn by mutableIntStateOf(0)

  /** That line for the app to draw: nothing while a BOOX's screen draws it. */
  fun line(page: Int): List<Int> = if (drawn >= 0 && page == lineOn && pen.quick?.on() != true) points else emptyList()
  private val before = ArrayDeque<Pair<Int, List<Stroke>>>()
  var undoes by mutableStateOf(false)
    private set

  private fun set(page: Int, strokes: List<Stroke>) {
    pages = if (strokes.isEmpty()) pages - page else pages + (page to strokes)
    app.scope.attempt(app) { app.notes.set(chapter.id, ChapterNotes(series.series.id, series.series.title, chapter.name), page, strokes) }
    app.notesSoon()
  }

  fun remember(page: Int) {
    before.addLast(page to pages[page].orEmpty())
    if (before.size > 100) before.removeFirst()
    undoes = true
  }

  fun draw(at: OnScreen, p: Offset) {
    val (x, y) = at.x(p) to at.y(p)
    // Points on top of each other say nothing.
    if (points.isNotEmpty() && kotlin.math.abs(points[points.size - 2] - x) + kotlin.math.abs(points.last() - y) < 8) return
    lineOn = at.page
    points += x
    points += y
    if (pen.quick?.on() != true) drawn++
  }

  fun finish() {
    val page = lineOn ?: return
    val line = points.toIntArray()
    cancel()
    remember(page)
    set(page, pages[page].orEmpty() + Stroke(pen.colour, pen.width, line))
  }

  fun cancel() {
    lineOn = null
    points.clear()
    drawn++
  }

  /** Whether something went. */
  fun erase(at: OnScreen, p: Offset, radius: Float, first: Boolean): Boolean {
    val old = pages[at.page] ?: return false
    val left = old.filterNot { it.touched(p.x - at.at.x, p.y - at.at.y, radius, at.size.width, at.size.height) }
    if (left.size == old.size) return false
    if (first) remember(at.page)
    set(at.page, left)
    return true
  }

  fun undo() {
    val (page, strokes) = before.removeLastOrNull() ?: return
    undoes = before.isNotEmpty()
    set(page, strokes)
    pen.changed++
  }

  fun clear(page: Int) {
    if (page !in pages) return
    remember(page)
    set(page, emptyList())
    pen.changed++
  }
}

private val PointerInputChange.pen get() = type == PointerType.Stylus || type == PointerType.Eraser

/** Written on: what the pen does here is taken before the page could be turned or moved by it. */
fun Modifier.written(desk: Desk, key: Any?, where: () -> List<OnScreen>): Modifier = if (!desk.pen.on) this else pointerInput(desk, key) {
  val radius = 10.dp.toPx()
  var writer: PointerId? = null
  var page: OnScreen? = null
  var erases = false
  var erased = false
  try {
    awaitPointerEventScope {
      while (true) {
        val e = awaitPointerEvent(PointerEventPass.Initial)
        e.changes.firstOrNull { it.pen }?.let { desk.pen.nearAt = it.uptimeMillis }
        if (writer == null) {
          val c = e.changes.firstOrNull { it.changedToDownIgnoreConsumed() && (it.pen || (desk.pen.fingers && e.changes.size == 1)) }
          val under = c?.let { where().firstOrNull { s -> Rect(s.at, s.size).contains(c.position) } }
          if (c != null && under != null) {
            writer = c.id
            page = under
            // The other end of the pen, or its button.
            erases = desk.pen.erasing || c.type == PointerType.Eraser || (c.pen && (e.buttons.isPrimaryPressed || e.buttons.isSecondaryPressed))
            erased = false
            if (erases) erased = desk.erase(under, c.position, radius, true) else desk.draw(under, c.position)
            desk.pen.quick?.down()
            e.changes.forEach { it.consume() }
          } else if (e.changes.any { it.pressed } && e.changes[0].uptimeMillis - desk.pen.nearAt < PALM_MS) {
            e.changes.forEach { it.consume() }
          }
          continue
        }
        val c = e.changes.firstOrNull { it.id == writer }
        val on = page!!
        if (c == null) {
          // Its lift got lost: the line is as good as any.
          if (erases) desk.pen.changed++ else desk.finish()
          writer = null
          continue
        }
        if (!c.pen && e.changes.count { it.pressed } >= 2) {
          // Two fingers: the page is made larger, not written on.
          desk.cancel()
          writer = null
          continue
        }
        for (p in c.historical.map { it.position } + c.position) {
          if (erases) erased = desk.erase(on, p, radius, !erased) || erased else desk.draw(on, p)
        }
        e.changes.forEach { it.consume() }
        if (!c.pressed) {
          writer = null
          if (erases) {
            desk.pen.changed++
          } else {
            desk.finish()
            desk.pen.quick?.up()
          }
        }
      }
    }
  } finally {
    // The page went from under the pen: what is written so far stays.
    if (writer != null) desk.finish()
  }
}

/** For so long after the pen was near, a touch is the hand that writes. */
private const val PALM_MS = 1_000

private fun DrawScope.line(points: List<Int>, colour: Int, width: Int, on: OnScreen) {
  fun at(i: Int) = Offset(on.at.x + points[i] * on.size.width / WHOLE, on.at.y + points[i + 1] * on.size.height / WHOLE)
  val wide = width * on.size.width / WHOLE
  if (points.size <= 2) return drawCircle(Color(colour), wide * 0.6f, at(0))
  val path = Path()
  at(0).let { path.moveTo(it.x, it.y) }
  // Through the middles, so that the corners between the points are round.
  for (i in 2..points.size - 4 step 2) {
    val (a, b) = at(i) to at(i + 2)
    path.quadraticTo(a.x, a.y, (a.x + b.x) / 2, (a.y + b.y) / 2)
  }
  at(points.size - 2).let { path.lineTo(it.x, it.y) }
  drawPath(path, Color(colour), style = androidx.compose.ui.graphics.drawscope.Stroke(wide, cap = StrokeCap.Round, join = StrokeJoin.Round))
}

/** What is written on these pages. */
@Composable
fun Ink(desk: Desk, on: List<Int>, modifier: Modifier, where: DrawScope.() -> List<OnScreen>) {
  val noted = on.filter { it in desk.pages }
  if (noted.isEmpty() && !desk.pen.on) return
  val says = if (noted.isEmpty()) Modifier else Modifier.semantics { contentDescription = "Notes on page " + noted.joinToString(" and ") { "${it + 1}" } }
  // A layer of its own: the page below isn't drawn again for every move of the pen.
  Canvas(modifier.graphicsLayer { clip = true }.then(says)) {
    for (s in where()) {
      clipRect(s.at.x, s.at.y, s.at.x + s.size.width, s.at.y + s.size.height) {
        desk.pages[s.page]?.forEach { line(it.points.asList(), it.colour, it.width, s) }
        desk.line(s.page).takeIf { it.isNotEmpty() }?.let { line(it, desk.pen.colour, desk.pen.width, s) }
      }
    }
  }
}

/** Tells the BOOX where its own line may be, and stops it whenever the app has to draw. */
@Composable
fun QuickLine(pen: Pen) {
  val quick = pen.quick ?: return
  LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { quick.stop() }
  LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { pen.changed++ }
  DisposableEffect(quick) { onDispose { quick.stop() } }
  // Not under the notification shade or a dialog.
  val front = LocalWindowInfo.current.isWindowFocused
  LaunchedEffect(pen.on, pen.erasing, pen.moving, pen.area, pen.corner, pen.width, pen.colour, pen.pageWidth, pen.changed, front) {
    quick.stop()
    val a = pen.area
    if (!front || !pen.on || pen.erasing || pen.moving || a == null || a.isEmpty) return@LaunchedEffect
    delay(DRAWN_MS)
    quick.start(intArrayOf(a.left.toInt(), a.top.toInt(), a.right.toInt(), a.bottom.toInt()), intArrayOf(), 0, (pen.width * pen.pageWidth / WHOLE).coerceAtLeast(1f), floatArrayOf(), pen.colour)
  }
}

/** The app's picture has to be on the screen first. */
private const val DRAWN_MS = 350L

@Composable
fun DeskBar(desk: Desk, page: Int, modifier: Modifier) = Column(modifier.background(colours.panel)) {
  Row(Modifier.fillMaxWidth().height(DESK_BAR - 1.dp).padding(horizontal = 4.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
    val small = Modifier.size(40.dp)
    PicButton(Pic.CLOSE, "Stop writing", small) { desk.pen.on = false }
    for ((ink, says) in INKS) Dot(says, 18, Color(ink), !desk.pen.erasing && desk.pen.colour == ink) { desk.pen.use(ink = ink) }
    val at = WIDTHS.indexOf(desk.pen.width).coerceAtLeast(0)
    Dot("Width of the line", listOf(5, 9, 14)[at], colours.ink, false) { desk.pen.use(wide = WIDTHS[(at + 1) % WIDTHS.size]) }
    PicButton(Pic.ERASER, "Eraser", small, on = desk.pen.erasing) { desk.pen.erasing = !desk.pen.erasing }
    PicButton(Pic.UNDO, "Undo", small, colour = if (desk.undoes) null else colours.soft) { desk.undo() }
    PicButton(Pic.HAND, if (desk.pen.fingers) "A finger writes" else "A finger turns pages", small, on = desk.pen.fingers) { desk.pen.useFingers(!desk.pen.fingers) }
    PicButton(Pic.TRASH, "Clear this page", small, colour = if (page in desk.pages) null else colours.soft) { desk.clear(page) }
  }
  Rule()
}

@Composable
private fun Dot(says: String, size: Int, colour: Color, on: Boolean, pick: () -> Unit) = Box(
  Modifier.size(40.dp).clickable(role = Role.Button, onClick = pick).semantics {
    contentDescription = says
    selected = on
  },
  Alignment.Center,
) {
  if (on) Box(Modifier.size(30.dp).border(2.dp, colours.ink, CircleShape))
  Box(Modifier.size(size.dp).background(colour, CircleShape))
}

/** Every page with something written on it. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun NotesScreen(nav: Nav) {
  val app = app
  val all by app.notes.all.collectAsStateWithLifecycle()
  val some = remember(all) { all.entries.filter { it.value.pages.isNotEmpty() }.sortedByDescending { it.value.at } }
  Column(Modifier.fillMaxSize()) {
    Bar("Notes", nav::back)
    if (some.isEmpty()) return Empty("Nothing written yet. In the reader, tap the middle of a page, then the pen.")
    LazyColumn(Modifier.fillMaxSize().navigationBarsPadding(), flingBehavior = calmFling()) {
      items(some, { it.key }) { (chapter, n) ->
        Line(n.title, "${n.name} · ${moment(n.at)}", pic = Pic.PEN)
        FlowRow(Modifier.padding(start = 50.dp, end = 16.dp, bottom = 12.dp), Arrangement.spacedBy(8.dp), Arrangement.spacedBy(8.dp)) {
          n.pages.keys.sorted().forEach { p -> Push("Page ${p + 1}") { nav.go(Spot.Read(n.series, chapter, page = p)) } }
        }
        Rule()
      }
    }
  }
}
