package io.github.alneb.tankobon

import android.content.Context
import java.io.File
import kotlin.math.hypot
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable

/** A line of the pen on a page. Its points are x and y in turn, in ten-thousandths of the page's width and height, and
 *  `width` in those of the page's width: it lies on the same spot of the picture whatever the screen. */
@Serializable
class Stroke(val colour: Int, val width: Int, val points: IntArray)

const val WHOLE = 10_000

/** What was written on a chapter's pages, with enough to name it without the server. */
@Serializable
data class ChapterNotes(val series: Long, val title: String, val name: String, val at: Long = 0, val pages: Map<Int, List<Stroke>> = emptyMap())

/** Whether an eraser of `radius` at `x`, `y` touches the line, all in pixels of a page `w` × `h`. */
fun Stroke.touched(x: Float, y: Float, radius: Float, w: Float, h: Float): Boolean {
  val reach = radius + width * w / WHOLE / 2
  fun px(i: Int) = points[i] * w / WHOLE
  fun py(i: Int) = points[i + 1] * h / WHOLE
  if (points.size == 2) return hypot(px(0) - x, py(0) - y) <= reach
  for (i in 0..points.size - 4 step 2) {
    val (ax, ay) = px(i) to py(i)
    val (dx, dy) = (px(i + 2) - ax) to (py(i + 2) - ay)
    val long = dx * dx + dy * dy
    val t = if (long == 0f) 0f else (((x - ax) * dx + (y - ay) * dy) / long).coerceIn(0f, 1f)
    if (hypot(ax + t * dx - x, ay + t * dy - y) <= reach) return true
  }
  return false
}

/** The notes on this device: a file for each chapter. They stay when a chapter kept here goes. */
class Notes(context: Context) {
  private val root = File(context.filesDir, "notes")
  private val writing = Mutex()

  val all = MutableStateFlow<Map<Long, ChapterNotes>>(emptyMap())

  suspend fun load() = withContext(Dispatchers.IO) {
    all.value = root.listFiles().orEmpty().mapNotNull { f ->
      val chapter = f.name.removeSuffix(".json").toLongOrNull() ?: return@mapNotNull null
      runCatching { chapter to json.decodeFromString<ChapterNotes>(f.readText()) }.getOrNull()
    }.toMap()
  }

  /** A page as it now is; `about` names the chapter. */
  suspend fun set(chapter: Long, about: ChapterNotes, page: Int, strokes: List<Stroke>) {
    all.update { old ->
      val pages = old[chapter]?.pages.orEmpty().let { if (strokes.isEmpty()) it - page else it + (page to strokes) }
      if (pages.isEmpty()) old - chapter else old + (chapter to about.copy(at = now(), pages = pages))
    }
    withContext(Dispatchers.IO) {
      // One after the other, and each writes what is newest.
      writing.withLock {
        val file = File(root, "$chapter.json")
        val new = all.value[chapter]
        if (new == null) {
          file.delete()
        } else {
          root.mkdirs()
          file.writeWhole(json.encodeToString(new))
        }
      }
    }
  }

  suspend fun forget() = withContext(Dispatchers.IO) {
    writing.withLock {
      all.value = emptyMap()
      root.deleteRecursively()
    }
  }
}
