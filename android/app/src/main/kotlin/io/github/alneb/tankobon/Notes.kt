package io.github.alneb.tankobon

import android.content.Context
import java.io.File
import java.io.IOException
import kotlin.math.hypot
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.put

/** A line of the pen on a page. Its points are x and y in turn, in ten-thousandths of the page's width and height, and
 *  `width` in those of the page's width: it lies on the same spot of the picture whatever the screen. */
@Serializable
class Stroke(val colour: Int, val width: Int, val points: IntArray)

const val WHOLE = 10_000

/** What was written on a chapter's pages, with enough to name it without the server. */
@Serializable
data class ChapterNotes(
  val series: Long,
  val title: String,
  val name: String,
  val at: Long = 0,
  val pages: Map<Int, List<Stroke>> = emptyMap(),
  /** When each page was last written on or wiped, in milliseconds: the newest wins between devices. */
  val stamps: Map<Int, Long> = emptyMap(),
  /** The pages the server does not have yet. */
  val unsent: Set<Int> = emptySet(),
)

/** A page as the server tells of it. */
@Serializable
data class SentNotes(
  val seq: Long, val chapterId: Long, val page: Int, val at: Long, val strokes: List<Stroke>, val chapter: String, val seriesId: Long, val series: String,
)

@Serializable
data class SentPages(val pages: List<SentNotes>, val latest: Long)

/** With this page as it now is, written on here. */
fun ChapterNotes.wrote(page: Int, strokes: List<Stroke>, ms: Long) = copy(
  at = ms / 1000, pages = if (strokes.isEmpty()) pages - page else pages + (page to strokes),
  // Also when this device's clock is behind the one that wrote before.
  stamps = stamps + (page to maxOf(ms, (stamps[page] ?: 0) + 1)), unsent = unsent + page,
)

/** With what another device wrote, unless this one wrote on the page later. */
fun ChapterNotes?.with(p: SentNotes): ChapterNotes {
  val old = this ?: ChapterNotes(p.seriesId, p.series, p.chapter)
  if ((old.stamps[p.page] ?: 0) >= p.at) return old
  return old.copy(
    at = maxOf(old.at, p.at / 1000), pages = if (p.strokes.isEmpty()) old.pages - p.page else old.pages + (p.page to p.strokes),
    stamps = old.stamps + (p.page to p.at), unsent = old.unsent - p.page,
  )
}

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

/** The notes, on this device first: a file for each chapter, which stays when a chapter kept here goes. Then on the server,
 *  which passes them on to the person's other devices. */
class Notes(context: Context, private val net: Net, private val prefs: Prefs) {
  private val root = File(context.filesDir, "notes")
  private val writing = Mutex()
  private val syncing = Mutex()

  val all = MutableStateFlow<Map<Long, ChapterNotes>>(emptyMap())

  suspend fun load() = withContext(Dispatchers.IO) {
    all.value = root.listFiles().orEmpty().mapNotNull { f ->
      val chapter = f.name.removeSuffix(".json").toLongOrNull() ?: return@mapNotNull null
      runCatching { chapter to json.decodeFromString<ChapterNotes>(f.readText()) }.getOrNull()
    }.toMap()
  }

  /** A page as it now is; `about` names the chapter. */
  suspend fun set(chapter: Long, about: ChapterNotes, page: Int, strokes: List<Stroke>) =
    change(chapter) { (it ?: about).wrote(page, strokes, System.currentTimeMillis()) }

  private suspend fun change(chapter: Long, how: (ChapterNotes?) -> ChapterNotes) {
    all.update { it + (chapter to how(it[chapter])) }
    withContext(Dispatchers.IO) {
      // One after the other, and each writes what is newest.
      writing.withLock {
        val file = File(root, "$chapter.json")
        val new = all.value[chapter] ?: return@withLock
        root.mkdirs()
        file.writeWhole(json.encodeToString(new))
      }
    }
  }

  /** Sends what the server lacks and takes what other devices wrote. What fails goes the next time. */
  suspend fun sync() {
    if (prefs.guest || prefs.server == null) return
    syncing.withLock {
      try {
        send()
        take()
      } catch (_: IOException) {
        // No connection.
      } catch (_: SignedOut) {
        // The bar over the screens says so.
      } catch (_: Refused) {
        // A server from before there were notes.
      }
    }
  }

  private suspend fun send() {
    for ((chapter, n) in all.value) {
      // Pages without a stamp were written by the first version, which sent none.
      for (page in n.unsent + (n.pages.keys - n.stamps.keys)) {
        val at = n.stamps[page] ?: (n.at * 1000)
        val body = buildJsonObject {
          put("at", at)
          put("strokes", json.encodeToJsonElement(n.pages[page].orEmpty()))
        }
        try {
          net.send("/api/chapters/$chapter/notes/$page", "PUT", body)
        } catch (e: Refused) {
          // The chapter is gone from the server, or the server is old: they stay here.
          if (e.code in setOf(404, 413, 422)) break
          throw e
        }
        // Unless more was written meanwhile.
        change(chapter) { now -> now!!.let { if ((it.stamps[page] ?: at) == at) it.copy(stamps = it.stamps + (page to at), unsent = it.unsent - page) else it } }
      }
    }
  }

  private suspend fun take() {
    while (true) {
      val new = net.get<SentPages>("/api/notes?since=${prefs.notesSeen}")
      // The server began anew, from an older copy of itself.
      if (new.latest < prefs.notesSeen) prefs.notesSeen = 0 else if (new.pages.isEmpty()) return
      if (new.latest == 0L) return
      for (p in new.pages) {
        val here = all.value[p.chapterId]
        if (here.with(p) != here) change(p.chapterId) { it.with(p) }
        prefs.notesSeen = p.seq
      }
    }
  }

  suspend fun forget() = withContext(Dispatchers.IO) {
    writing.withLock {
      all.value = emptyMap()
      prefs.notesSeen = 0
      root.deleteRecursively()
    }
  }
}
