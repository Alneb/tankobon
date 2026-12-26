package io.github.alneb.tankobon

import kotlinx.serialization.Serializable
import kotlin.math.abs
import kotlin.math.floor

private val WORK = Regex("""^(.*?)\s+-\s+(?:chapter|ch\.?|episode|ep\.?)\s*\d""", RegexOption.IGNORE_CASE)

/** The work a chapter belongs to, for a folder that holds several: the text before " - Chapter". Empty for the main one. */
fun work(c: Chapter): String = WORK.find(c.name)?.groupValues?.get(1)?.lowercase().orEmpty()

/** Whole chapters missing between two of the same work. A jump of 50 or more is two numberings, not a hole. */
fun missing(a: Chapter?, b: Chapter?): Int {
  val (x, y) = (a?.number ?: return 0) to (b?.number ?: return 0)
  if (work(a) != work(b)) return 0
  val gap = (abs(floor(y) - floor(x)) - 1).toInt()
  return if (gap in 1..<50) gap else 0
}

/** How a series' chapters are listed, shared with the web UI. Filters: 1 only these, -1 without these, 0 all. */
@Serializable
data class ChapterView(
  val sort: String = "source",
  val desc: Boolean = true,
  val downloaded: Int = 0,
  val unread: Int = 0,
  val bookmarked: Int = 0,
  val excluded: List<String> = emptyList(),
  val title: String = "name",
) {
  val filtering get() = downloaded != 0 || unread != 0 || bookmarked != 0 || excluded.isNotEmpty()

  companion object {
    fun of(text: String?): ChapterView = try {
      text?.let { json.decodeFromString<ChapterView>(it) } ?: ChapterView()
    } catch (_: IllegalArgumentException) {
      ChapterView()
    }
  }
}

/** Chapters as the view says, from a list in reading order; `keep` is never left out. */
fun List<Chapter>.shown(v: ChapterView, keep: Long? = null, ordered: Boolean = true, here: Set<Long> = emptySet()): List<Chapter> {
  fun ok(want: Int, has: Boolean) = want == 0 || (want == 1) == has
  val some = filter {
    it.id == keep || (ok(v.downloaded, it.downloaded || it.id in here) && ok(v.unread, !it.read) && ok(v.bookmarked, it.bookmarked) &&
      it.scanlator?.trim().orEmpty() !in v.excluded)
  }
  if (!ordered) return some
  // The sort keeps the order of equals: reading order.
  val sorted = when (v.sort) {
    "number" -> some.sortedBy { it.number ?: -1.0 }
    "date" -> some.sortedBy { it.uploadedAt ?: it.fetchedAt }
    else -> some
  }
  return if (v.desc) sorted.reversed() else sorted
}

/** The next (`by` = 1) or previous (-1) chapter of the same work, else simply the neighbour. The same number from another
 *  group is stepped over; of several with the next number, the current chapter's group wins. */
fun List<Chapter>.neighbour(of: Long, by: Int): Chapter? {
  val at = indexOfFirst { it.id == of }
  if (at < 0) return null
  val current = this[at]
  val rest = if (by > 0) drop(at + 1) else take(at).reversed()
  fun same(c: Chapter) = current.number != null && c.number == current.number
  val pool = mutableListOf<Chapter>()
  for (c in rest) {
    if (work(c) != work(current) || same(c)) continue
    if (pool.isNotEmpty() && (c.number == null || c.number != pool[0].number)) break
    pool += c
    if (c.number == null) break
  }
  return pool.firstOrNull { it.scanlator != null && it.scanlator == current.scanlator } ?: pool.firstOrNull() ?: rest.firstOrNull { !same(it) }
}

/** What one turn shows: a page, two side by side, or half of a wide one (0 is read first). */
data class Leaf(val pages: List<Int>, val half: Int? = null)

fun leaves(count: Int, wide: Set<Int>, spread: Boolean, coverAlone: Boolean, split: Boolean): List<Leaf> = buildList {
  var i = 0
  if (spread && coverAlone && count > 0) add(Leaf(listOf(i++)))
  while (i < count) {
    when {
      spread && i + 1 < count && i !in wide && i + 1 !in wide -> add(Leaf(listOf(i, ++i)))
      !spread && split && i in wide -> {
        add(Leaf(listOf(i), 0))
        add(Leaf(listOf(i), 1))
      }
      else -> add(Leaf(listOf(i)))
    }
    i++
  }
}

enum class Tap { PREVIOUS, NEXT, LEFT, RIGHT, MENU }

private class Zone(val x: Float, val y: Float, val w: Float, val h: Float, val does: Tap)

private const val A = 0.33f
private const val B = 0.67f

private val LAYOUTS = mapOf(
  "rl" to listOf(Zone(0f, 0f, A, 1f, Tap.LEFT), Zone(B, 0f, A, 1f, Tap.RIGHT)),
  "l" to listOf(
    Zone(0f, 0f, 1f, A, Tap.PREVIOUS), Zone(0f, A, A, B - A, Tap.PREVIOUS),
    Zone(B, A, A, B - A, Tap.NEXT), Zone(0f, B, 1f, A, Tap.NEXT),
  ),
  "kindle" to listOf(Zone(0f, A, A, B, Tap.PREVIOUS), Zone(A, A, B, B, Tap.NEXT)),
  "edge" to listOf(Zone(0f, 0f, A, 1f, Tap.NEXT), Zone(B, 0f, A, 1f, Tap.NEXT), Zone(A, B, B - A, A, Tap.PREVIOUS)),
  "off" to emptyList(),
)

/** What a tap at `x`, `y` (fractions of the screen) does. `mirror` swaps the sides. */
fun tapAt(layout: String, x: Float, y: Float, mirror: Boolean = false): Tap {
  val at = if (mirror) 1 - x else x
  return LAYOUTS[layout].orEmpty().firstOrNull { at >= it.x && at < it.x + it.w && y >= it.y && y < it.y + it.h }?.does ?: Tap.MENU
}

/** The library as its view says: what matches, in order. */
fun List<LibrarySeries>.shown(v: LibraryView, category: Long?, query: String, here: Set<Long>, sort: String? = null): List<LibrarySeries> {
  fun ok(want: Int, has: Boolean) = want == 0 || (want == 1) == has
  val words = query.trim().lowercase().split(' ').filter { it.isNotEmpty() }
  val some = filter { s ->
    val title = s.title.lowercase()
    // A search looks in every category.
    (words.isNotEmpty() || category == null || category in s.categories || (category == 0L && s.categories.isEmpty())) &&
      words.all { it in title } &&
      ok(v.unread, s.unread > 0) && ok(v.downloaded, s.downloaded > 0 || s.id in here) && ok(v.started, s.started) &&
      ok(v.completed, s.status == "completed")
  }
  val title = compareBy(String.CASE_INSENSITIVE_ORDER, LibrarySeries::title)
  // Newest or most first; `desc` turns any of them round.
  val order: Comparator<LibrarySeries> = when (sort ?: v.sort) {
    "read" -> compareByDescending<LibrarySeries> { it.lastReadAt ?: 0L }.then(title)
    "latest" -> compareByDescending<LibrarySeries> { it.latestAt ?: 0L }.then(title)
    "added" -> compareByDescending<LibrarySeries> { it.addedAt ?: 0L }.then(title)
    "unread" -> compareByDescending<LibrarySeries> { it.unread }.then(title)
    "chapters" -> compareByDescending<LibrarySeries> { it.chapters }.then(title)
    else -> title
  }
  return some.sortedWith(if (v.desc) order.reversed() else order)
}

private val LINK = Regex("""\[([^]]*)]\([^)]*\)""")
private val STRONG = Regex("""(\*\*|__)(.+?)\1""")
private val MARKS = Regex("""^\s{0,3}(#{1,6}\s+|[-*_]{3,}\s*$|>\s?)""", RegexOption.MULTILINE)
private val GAPS = Regex("""\n{3,}""")

/** A source's description as plain text: some write Markdown. */
fun plain(md: String): String = md.replace(LINK, "$1").replace(STRONG, "$2").replace(MARKS, "").replace(GAPS, "\n\n").trim()
