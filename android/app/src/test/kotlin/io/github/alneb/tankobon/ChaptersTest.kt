package io.github.alneb.tankobon

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ChaptersTest {
  private fun c(id: Long, number: Double? = id.toDouble(), name: String = "Chapter $number", group: String? = null, read: Boolean = false) =
    Chapter(id, name, number = number, scanlator = group, read = read)

  @Test fun `the next chapter is not the same one from another group`() {
    val all = listOf(c(1, 1.0, group = "A"), c(2, 1.0, group = "B"), c(3, 2.0, group = "B"), c(4, 2.0, group = "A"))
    assertEquals(4L, all.neighbour(1, 1)?.id)
    assertEquals(3L, all.neighbour(2, 1)?.id)
    assertNull(all.neighbour(4, 1))
  }

  @Test fun `going back finds the chapter before`() {
    val all = listOf(c(1), c(2), c(3))
    assertEquals(1L, all.neighbour(2, -1)?.id)
    assertNull(all.neighbour(1, -1))
  }

  @Test fun `a side work in the same folder is stepped over`() {
    val all = listOf(c(1), c(9, 1.0, "NOiSE - Chapter 1"), c(2))
    assertEquals(2L, all.neighbour(1, 1)?.id)
  }

  @Test fun `missing chapters are counted, a new numbering is not`() {
    assertEquals(2, missing(c(1), c(4)))
    assertEquals(0, missing(c(1), c(2)))
    assertEquals(0, missing(c(1), c(200)))
    assertEquals(0, missing(null, c(2)))
  }

  @Test fun `a view filters and turns round`() {
    val all = listOf(c(1, read = true), c(2), c(3, group = "X"))
    assertEquals(listOf(3L, 2L), all.shown(ChapterView(unread = 1)).map { it.id })
    assertEquals(listOf(1L, 2L), all.shown(ChapterView(desc = false, excluded = listOf("X"))).map { it.id })
    assertEquals(listOf(1L, 2L), all.shown(ChapterView(unread = 1, excluded = listOf("X")), keep = 1, ordered = false).map { it.id })
    assertEquals(listOf(2L), all.shown(ChapterView(downloaded = 1), here = setOf(2L)).map { it.id })
  }

  @Test fun `the web's view is read, and nonsense is the default`() {
    assertEquals(ChapterView(sort = "number", desc = false), ChapterView.of("""{"sort":"number","desc":false,"other":1}"""))
    assertEquals(ChapterView(), ChapterView.of("nonsense"))
    assertEquals(ChapterView(), ChapterView.of(null))
  }

  @Test fun `pages pair up around the first and the wide ones`() {
    assertEquals(listOf(listOf(0), listOf(1, 2), listOf(3), listOf(4, 5)), leaves(6, setOf(3), true, true, false).map { it.pages })
    assertEquals(listOf(listOf(0, 1), listOf(2)), leaves(3, emptySet(), true, false, false).map { it.pages })
  }

  @Test fun `a wide page is two halves`() =
    assertEquals(listOf(Leaf(listOf(0)), Leaf(listOf(1), 0), Leaf(listOf(1), 1)), leaves(2, setOf(1), false, true, true))

  @Test fun `taps turn as the layouts say`() {
    assertEquals(Tap.LEFT, tapAt("rl", 0.1f, 0.5f))
    assertEquals(Tap.MENU, tapAt("rl", 0.5f, 0.5f))
    assertEquals(Tap.RIGHT, tapAt("rl", 0.9f, 0.5f))
    assertEquals(Tap.PREVIOUS, tapAt("l", 0.5f, 0.1f))
    assertEquals(Tap.NEXT, tapAt("l", 0.5f, 0.9f))
    // The sides swapped: a tap on the left does what one on the right did.
    assertEquals(Tap.RIGHT, tapAt("rl", 0.1f, 0.5f, mirror = true))
    assertEquals(Tap.PREVIOUS, tapAt("kindle", 0.9f, 0.5f, mirror = true))
    assertEquals(Tap.MENU, tapAt("off", 0.1f, 0.5f))
  }

  @Test fun `the library sorts and filters`() {
    val all = listOf(LibrarySeries(1, "beta", unread = 2, categories = listOf(5)), LibrarySeries(2, "Alpha", lastReadAt = 9), LibrarySeries(3, "gamma"))
    assertEquals(listOf(2L, 1L, 3L), all.shown(LibraryView(), null, "", emptySet()).map { it.id })
    assertEquals(listOf(2L, 1L, 3L), all.shown(LibraryView(sort = "read"), null, "", emptySet()).map { it.id })
    assertEquals(listOf(1L), all.shown(LibraryView(), 5, "", emptySet()).map { it.id })
    assertEquals(listOf(2L, 3L), all.shown(LibraryView(), 0, "", emptySet()).map { it.id })
    // A search looks outside the open category too.
    assertEquals(listOf(3L), all.shown(LibraryView(), 5, "gam", emptySet()).map { it.id })
  }

  @Test fun `descriptions lose their Markdown`() = assertEquals("Bold link\nend", plain("**Bold** [link](https://x)\n# end"))
}
