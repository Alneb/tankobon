package io.github.alneb.tankobon.ui

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import coil3.SingletonImageLoader
import coil3.request.ErrorResult
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.size.Dimension
import coil3.size.Precision
import coil3.size.Scale
import coil3.size.Size as SizeOf
import coil3.toBitmap
import io.github.alneb.tankobon.App
import io.github.alneb.tankobon.Eink
import io.github.alneb.tankobon.ReaderPrefs
import io.github.alneb.tankobon.pageWidth
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

sealed interface PageState {
  data object Coming : PageState
  data object Failed : PageState
  class Ready(val image: ImageBitmap) : PageState
}

/** A chapter's pages, decoded: the ones around where the person is, so that a turn shows a page that is there already. */
class PageStore(
  private val app: App, private val context: Context, private val scope: CoroutineScope,
  private val chapter: Long, val count: Int, private val width: Int, private val height: Int, private val crop: Boolean, private val strip: Boolean,
) {
  val pages = mutableStateMapOf<Int, PageState>()

  /** Width over height of the pages seen so far; it stays when the page itself is let go. */
  val shapes = mutableStateMapOf<Int, Float>()

  /** Every page whole, also where margins are cut: notes lie on the whole page. */
  var whole = false
    private set
  var noted: (Int) -> Boolean = { false }

  private val coming = HashMap<Int, Job>()
  private val loader = SingletonImageLoader.get(context)

  private fun request(chapter: Long, n: Int): ImageRequest {
    val file = app.offline.page(chapter, n)
    val data = file ?: app.net.url("/api/chapters/$chapter/pages/$n?w=${pageWidth(width)}${if (crop && !whole && !noted(n)) "&crop=1" else ""}")
    val b = ImageRequest.Builder(context).data(data)
      // A strip's page can be taller than the graphics chip takes in one piece.
      .allowHardware(!strip)
    // On e-ink a page scaled once, to the panel's own pixels, is sharper than one scaled again as it is drawn.
    if (Eink.on && !strip) b.size(width, height).scale(Scale.FIT).precision(Precision.EXACT) else b.size(SizeOf(widest(width, strip), Dimension.Undefined))
    return b.build()
  }

  fun want(n: Int) {
    if (n !in 0 until count || n in pages) return
    pages[n] = PageState.Coming
    coming[n] = scope.launch {
      pages[n] = when (val r = loader.execute(request(chapter, n))) {
        is SuccessResult -> {
          val image = r.image.toBitmap().asImageBitmap()
          shapes[n] = image.width.toFloat() / image.height
          PageState.Ready(image)
        }
        is ErrorResult -> PageState.Failed
      }
    }
  }

  fun showWhole(yes: Boolean) {
    if (whole == yes) return
    whole = yes
    if (crop) pages.keys.toList().forEach(::again)
  }

  fun again(n: Int) {
    // One still on its way may be the page as it was asked for before.
    coming.remove(n)?.cancel()
    pages.remove(n)
    want(n)
  }

  /** The person is at page `n`: this one first, then the way they read, and the one before. */
  fun near(n: Int) {
    for (p in listOf(n) + (n + 1..n + AHEAD) + (n - 1)) want(p)
    pages.keys.filter { it < n - BEHIND || it > n + AHEAD + 3 }.forEach { if (pages[it] !is PageState.Coming) pages.remove(it) }
  }

  /** The first page of the next chapter, into the cache. */
  fun peek(next: Long) {
    loader.enqueue(request(next, 0))
  }

  private companion object {
    const val AHEAD = 5
    const val BEHIND = 3
  }
}

/** How wide a page is decoded at most: a scan can be several times the screen, and nine of those are too much memory.
 *  Half as much again as the screen leaves something for a closer look. */
fun widest(screen: Int, strip: Boolean) = if (strip) screen else (screen * 3 / 2).coerceAtMost(2400)

/** How a leaf lies on the screen: as large as it fits, or as wide as the screen; larger when pinched, and moved. */
class Zoom {
  var scale by mutableFloatStateOf(1f)
    private set
  var x by mutableFloatStateOf(0f)
    private set
  var y by mutableFloatStateOf(0f)
    private set
  private var view by mutableStateOf(Size.Zero)
  private var content by mutableStateOf(Size.Zero)

  private val maxX get() = ((content.width * scale - view.width) / 2).coerceAtLeast(0f)
  private val maxY get() = ((content.height * scale - view.height) / 2).coerceAtLeast(0f)
  val zoomed get() = scale > 1.01f

  /** `shape`: width over height of all that is shown. */
  fun lay(view: Size, shape: Float, fitWidth: Boolean) {
    val tall = Size(view.width, view.width / shape)
    val new = if (fitWidth || tall.height <= view.height) tall else Size(view.height * shape, view.height)
    if (this.view == view && content == new) return
    this.view = view
    content = new
    scale = 1f
    x = 0f
    y = maxY
  }

  /** Where it is drawn. */
  val rect: Pair<Offset, Size>
    get() {
      val size = Size(content.width * scale, content.height * scale)
      return Offset((view.width - size.width) / 2 + x, (view.height - size.height) / 2 + y) to size
    }

  /** Whether a finger going this way moves the page rather than turning it. */
  fun moves(dx: Float, dy: Float): Boolean =
    if (kotlin.math.abs(dx) > kotlin.math.abs(dy)) maxX > 0 && (if (dx > 0) x < maxX - 1 else x > 1 - maxX) else maxY > 0

  fun pan(dx: Float, dy: Float) {
    x = (x + dx).coerceIn(-maxX, maxX)
    y = (y + dy).coerceIn(-maxY, maxY)
  }

  fun pinch(by: Float, at: Offset) {
    val new = (scale * by).coerceIn(1f, 6f)
    val k = new / scale
    // What is under the fingers stays there.
    val (dx, dy) = (at.x - view.width / 2) to (at.y - view.height / 2)
    scale = new
    x = (dx - (dx - x) * k).coerceIn(-maxX, maxX)
    y = (dy - (dy - y) * k).coerceIn(-maxY, maxY)
  }

  fun toggle(at: Offset) = if (zoomed) pinch(1 / scale, at) else pinch(2.2f, at)

  /** Most of a screen further down (or up) a page taller than the screen; false at its end. */
  fun step(way: Int): Boolean {
    val new = (y - way * view.height * 0.85f).coerceIn(-maxY, maxY)
    if (kotlin.math.abs(new - y) < 2) return false
    y = new
    return true
  }

  /** At its foot, coming from the page after it. */
  fun foot() {
    y = -maxY
  }
}

/** What the reader's settings do to a page's colours; nothing when they do nothing. */
fun pageColours(p: ReaderPrefs): ColorMatrix? {
  if (!p.grey && !p.invert && p.brightness == 100 && p.contrast == 100 && p.colour == 100) return null
  val m = ColorMatrix()
  m.setToSaturation(if (p.grey) 0f else p.colour / 100f)
  // Contrast turns about the middle, brightness about black.
  val k = p.contrast / 100f * (p.brightness / 100f)
  val shift = 127.5f * (1 - p.contrast / 100f) * (p.brightness / 100f)
  val tone = ColorMatrix(floatArrayOf(k, 0f, 0f, 0f, shift, 0f, k, 0f, 0f, shift, 0f, 0f, k, 0f, shift, 0f, 0f, 0f, 1f, 0f))
  val out = then(m, tone)
  if (p.invert) {
    val turned = ColorMatrix(floatArrayOf(-1f, 0f, 0f, 0f, 255f, 0f, -1f, 0f, 0f, 255f, 0f, 0f, -1f, 0f, 255f, 0f, 0f, 0f, 1f, 0f))
    return then(out, turned)
  }
  return out
}

/** First `a`, then `b`. */
fun then(a: ColorMatrix, b: ColorMatrix): ColorMatrix {
  val out = FloatArray(20)
  for (row in 0..3) for (col in 0..4) {
    var v = if (col == 4) b[row, 4] else 0f
    for (k in 0..3) v += b[row, k] * a[k, col]
    out[row * 5 + col] = v
  }
  return ColorMatrix(out)
}
