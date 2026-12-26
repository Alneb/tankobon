package io.github.alneb.tankobon.ui

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import io.github.alneb.tankobon.App
import io.github.alneb.tankobon.Chapter
import io.github.alneb.tankobon.ChapterView
import io.github.alneb.tankobon.Leaf
import io.github.alneb.tankobon.SeriesPage
import io.github.alneb.tankobon.leaves
import io.github.alneb.tankobon.missing
import io.github.alneb.tankobon.neighbour
import io.github.alneb.tankobon.shown
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull

/** A chapter in the reader. */
class Part(val chapter: Chapter, val count: Int, val desk: Desk) {
  val id get() = chapter.id
  var store by mutableStateOf<PageStore?>(null)
}

/** What the reader shows at one place: pages; the name of a chapter that begins, in a strip; or a chapter's end. */
data class Shown(val part: Part, val kind: Kind, val leaf: Leaf? = null) {
  enum class Kind { PAGES, BEGIN, END }

  /** The same whatever comes before or after it. */
  val key = "${part.id} " + if (leaf == null) "$kind" else "${leaf.pages[0]} ${leaf.half ?: ""}"

  /** The last page of it. */
  val page get() = leaf?.pages?.last() ?: if (kind == Kind.BEGIN) 0 else part.count - 1

  fun has(chapter: Long, n: Int) = part.id == chapter && leaf != null && n in leaf.pages
}

/** How pages are laid on the screen. */
data class Lay(val width: Int, val height: Int, val crop: Boolean, val strip: Boolean)

/** The chapters in the reader, one after the other: the next is there before the last page of this one, and so is the one
 *  before, so that a chapter goes over into another as a page into the next. */
class Reel(private val app: App, private val context: Context, private val scope: CoroutineScope, val pen: Pen, series: SeriesPage) {
  var series by mutableStateOf(series)
  val parts = mutableStateListOf<Part>()

  /** Chapters whose end was shown, which then stays: it does not vanish under the person's eyes. */
  private val stops = mutableStateMapOf<Long, Unit>()

  /** Why a chapter did not come. */
  val failed = mutableStateMapOf<Long, String>()

  /** Whether the pages are being moved now. */
  var moving: () -> Boolean = { false }

  /** The pages on the screen, where there can be many. */
  var visible: () -> List<Pair<Part, Int>> = { emptyList() }
  private var lay: Lay? = null

  suspend fun part(chapter: Chapter): Part {
    val count = app.ahead.count(chapter.id)
    return Part(chapter, count, Desk(app, series, chapter, pen)).also { p -> p.store = lay?.let { store(p, it) } }
  }

  private fun store(p: Part, l: Lay) = PageStore(app, context, scope, p.id, p.count, l.width, l.height, l.crop, l.strip).also { s ->
    s.noted = { it in p.desk.pages }
    s.showWhole(pen.on)
  }

  fun lay(new: Lay) {
    if (lay == new) return
    lay = new
    fetched.clear()
    parts.forEach { it.store = store(it, new) }
  }

  private fun beside(chapter: Long, by: Int) = series.chapters
    .shown(ChapterView.of(series.series.chapterView).copy(unread = 0, downloaded = 0, bookmarked = 0), keep = chapter, ordered = false)
    .neighbour(chapter, by)

  fun next(chapter: Long) = beside(chapter, 1)

  fun previous(chapter: Long) = beside(chapter, -1)

  /** The chapter after this one, behind it. */
  suspend fun joinNext(chapter: Long) {
    val new = next(chapter) ?: return
    if (parts.lastOrNull()?.id == chapter) join(new) { p -> if (parts.lastOrNull()?.id == chapter) parts += p }
  }

  suspend fun joinPrevious(chapter: Long) {
    val new = previous(chapter) ?: return
    if (parts.firstOrNull()?.id != chapter) return
    join(new) { p ->
      // Everything moves on by its pages: not under a finger or a pen.
      snapshotFlow { moving() || pen.on }.first { !it }
      if (parts.firstOrNull()?.id == chapter) parts.add(0, p)
    }
  }

  private suspend fun join(chapter: Chapter, put: suspend (Part) -> Unit) {
    failed.remove(chapter.id)
    val why = troubleOf {
      val p = part(chapter)
      if (p.count > 0) put(p) else throw IllegalArgumentException("It has no pages.")
    }
    if (why != null) failed[chapter.id] = why
  }

  fun stopAt(chapter: Long) {
    stops[chapter] = Unit
  }

  /** All there is to turn or scroll through. */
  fun paged(spread: Boolean, coverAlone: Boolean, split: Boolean, stop: Boolean): List<Shown> = buildList {
    parts.forEachIndexed { i, p ->
      val wide = p.store?.shapes.orEmpty().filterValues { it > 1f }.keys.toSet()
      leaves(p.count, wide, spread, coverAlone, split).forEach { add(Shown(p, Shown.Kind.PAGES, it)) }
      val after = parts.getOrNull(i + 1)
      if (after == null || stop || p.id in stops || missing(p.chapter, after.chapter) > 0) add(Shown(p, Shown.Kind.END))
    }
  }

  fun strip(): List<Shown> = buildList {
    parts.forEachIndexed { i, p ->
      if (i > 0) add(Shown(p, Shown.Kind.BEGIN))
      for (n in 0 until p.count) add(Shown(p, Shown.Kind.PAGES, Leaf(listOf(n))))
    }
    parts.lastOrNull()?.let { add(Shown(it, Shown.Kind.END)) }
  }

  /** The pages from `n` of `p` on, over the chapters' borders; `back` counts the other way. */
  private fun from(p: Part, n: Int, many: Int, back: Boolean = false): List<Pair<Part, Int>> {
    val i = parts.indexOf(p)
    if (i < 0) return emptyList()
    val all = if (back) {
      (i downTo 0).asSequence().flatMap { k -> ((if (k == i) n else parts[k].count - 1) downTo 0).asSequence().map { parts[k] to it } }
    } else {
      (i until parts.size).asSequence().flatMap { k -> ((if (k == i) n else 0) until parts[k].count).asSequence().map { parts[k] to it } }
    }
    return all.take(many).toList()
  }

  /** The person is here: this page first, then the way they read, then what is before. What is far is let go. */
  fun near(p: Part, n: Int) {
    val on = from(p, n, 1 + DECODED)
    val back = from(p, n - 1, BEHIND, back = true)
    val seen = visible()
    // Up a strip a page has to have its height before it comes into sight.
    for ((part, page) in on + (if (lay?.strip == true) back else back.take(1)) + seen) part.store?.want(page)
    val stay = (from(p, n, DECODED + 4) + back + seen).groupBy({ it.first }, { it.second })
    parts.forEach { it.store?.keep(stay[it].orEmpty().toSet()) }
  }

  /** What was fetched already, so as not to ask again at every turn. */
  private val fetched = HashSet<Pair<Long, Int>>()

  /** For as long as the reader is open: what comes after the decoded pages, onto the disk. Two at a time, for the sake of
   *  whoever sends them, and only when nothing nearer is on its way. */
  suspend fun fetch(where: () -> Pair<Part, Int>) {
    while (true) {
      withTimeoutOrNull(10_000) { snapshotFlow { parts.any { it.store?.busy == true } }.first { !it } }
      val (p, n) = where()
      val two = from(p, n + 1, app.ahead.far()).filter { (part, page) -> (part.id to page) !in fetched }.take(2)
      if (two.isEmpty()) {
        snapshotFlow { where() to parts.size }.drop(1).first()
        continue
      }
      coroutineScope { two.map { (part, page) -> async { part.store?.fetch(page) } }.awaitAll() }
      two.forEach { (part, page) -> fetched += part.id to page }
    }
  }

  private companion object {
    const val DECODED = 5
    const val BEHIND = 3
  }
}
