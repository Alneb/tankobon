package io.github.alneb.tankobon

import android.view.InputDevice
import android.view.KeyEvent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import io.github.alneb.tankobon.ui.Spot
import io.github.alneb.tankobon.ui.Zoom
import io.github.alneb.tankobon.ui.modeOf
import io.github.alneb.tankobon.ui.onScreen
import io.github.alneb.tankobon.ui.pageColours
import io.github.alneb.tankobon.ui.sharedDomain
import io.github.alneb.tankobon.ui.toRead
import kotlinx.serialization.json.JsonArray
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RestTest {
  @Test fun `the server's answers are read`() {
    val s = json.decodeFromString<Library>("""{"series":[{"id":21,"title":"T","source":"1998944621602463790","last_read_at":null,"next_chapter":3924,"unread":6,"more":1}]}""").series[0]
    assertEquals("1998944621602463790", s.source)
    assertEquals(3924L, s.nextChapter)
    assertNull(s.lastReadAt)
  }

  @Test fun `settings go back as they came`() {
    val text = json.encodeToString(UpdateSettings.serializer(), UpdateSettings(deleteAfterRead = null, downloadAhead = 3))
    assertTrue(text, "\"download_ahead\":3" in text && "\"delete_after_read\":null" in text)
  }

  @Test fun `only changed filters are sent, by place`() {
    fun list(t: String) = json.parseToJsonElement(t) as JsonArray
    val was = list("""[{"type":"header","name":"h"},{"type":"select","state":0},{"type":"group","state":[{"type":"tristate","state":0},{"type":"tristate","state":0}]}]""")
    val now = list("""[{"type":"header","name":"h"},{"type":"select","state":0},{"type":"group","state":[{"type":"tristate","state":0},{"type":"tristate","state":2}]}]""")
    assertEquals("""[{"index":2,"state":[{"index":1,"state":2}]}]""", filterChanges(was, now).toString())
    assertEquals("[]", filterChanges(was, was).toString())
  }

  @Test fun `a chapter read here stays read and its time adds up`() {
    val then = Place(1, 5, read = true, seconds = 20, at = 1).then(Place(1, 2, seconds = 10, at = 2))
    assertEquals(Place(1, 2, read = true, seconds = 30, at = 2), then)
  }

  @Test fun `an old place gives way to a newer one elsewhere, a finished chapter does not`() {
    val server = Chapter(1, "c", lastReadAt = 100)
    assertFalse(Place(1, 3, at = 50).stillCounts(server))
    assertTrue(Place(1, 3, at = 150).stillCounts(server))
    assertTrue(Place(1, 3, read = true, at = 50).stillCounts(server))
  }

  @Test fun `reading goes on where it was`() {
    fun c(id: Long, read: Boolean, last: Long? = null) = Chapter(id, "c", read = read, lastReadAt = last)
    assertEquals(3L, toRead(listOf(c(1, false), c(2, true, 9), c(3, false)))?.id)
    assertEquals(2L, toRead(listOf(c(1, true, 5), c(2, false, 9), c(3, false)))?.id)
    assertNull(toRead(listOf(c(1, true, 5))))
  }

  @Test fun `an address is made whole`() {
    assertEquals("https://manga.example.org", serverAt(" manga.example.org/ "))
    assertEquals("http://10.0.0.2:4567", serverAt("http://10.0.0.2:4567"))
    assertEquals("https://example.org/manga", serverAt("example.org/manga/?x=1#y"))
    assertNull(serverAt("not an address"))
    assertNull(serverAt(""))
  }

  @Test fun `a login's cookie is for the domain both share`() {
    assertEquals("example.org", sharedDomain("auth.example.org", "manga.Example.org"))
    assertEquals("home.example.org", sharedDomain("home.example.org", "manga.home.example.org"))
    assertNull(sharedDomain("example.org", "example.net"))
    assertNull(sharedDomain("a.org", "b.org"))
  }

  @Test fun `releases and their checksums are found`() {
    assertEquals(12, buildAt("https://github.com/x/y/releases/tag/android-12"))
    assertNull(buildAt("https://github.com/x/y/releases/tag/1.0"))
    assertEquals("ab", sumOf("cd  other.apk\nab  tankobon.apk\n", "tankobon.apk"))
  }

  @Test fun `only new unread chapters are told of`() {
    fun e(id: Long, at: Long, read: Boolean = false) = Event(id, "c$id", 1, "S", at, read = read)
    assertEquals(listOf(3L), arrived(listOf(e(1, 5), e(2, 12, true), e(3, 11)), 10)["S"]?.map { it.chapterId })
  }

  @Test fun `calm refreshes keep their distance`() {
    val pace = Pace(5_000)
    assertTrue(pace.may(100))
    assertFalse(pace.may(5_000))
    assertTrue(pace.may(5_100))
    pace.now(9_000)
    assertFalse(pace.may(11_000))
    assertEquals(listOf(3, 6), (1..7).filter { refreshes(it, 3) })
    assertFalse(refreshes(4, 0))
  }

  @Test fun `keys turn pages, the volume only when wanted`() {
    assertEquals(1, way(KeyEvent.KEYCODE_PAGE_DOWN, false))
    assertEquals(0, way(KeyEvent.KEYCODE_VOLUME_DOWN, false))
    assertEquals(-1, way(KeyEvent.KEYCODE_VOLUME_UP, true))
  }

  @Test fun `a tall page is stepped through before it turns`() {
    val z = Zoom()
    z.lay(Size(100f, 100f), 0.5f, fitWidth = true)
    assertEquals(0f, z.rect.first.y, 0.01f)
    assertTrue(z.step(1))
    assertTrue(z.step(1))
    assertEquals(-100f, z.rect.first.y, 0.01f)
    assertFalse(z.step(1))
    // A page that fits does not move, and one drawn larger does.
    val fits = Zoom().apply { lay(Size(100f, 100f), 0.5f, fitWidth = false) }
    assertFalse(fits.step(1))
    assertFalse(fits.moves(0f, 5f))
    fits.pinch(3f, Offset(50f, 50f))
    assertTrue(fits.moves(0f, 5f))
  }

  @Test fun `colours change only when asked`() {
    assertNull(pageColours(ReaderPrefs()))
    val m = pageColours(ReaderPrefs(invert = true))!!
    assertEquals(255f, m[0, 4], 0.01f)
    // More contrast leaves the middle where it is.
    val c = pageColours(ReaderPrefs(contrast = 150))!!
    assertEquals(127.5f, (c[0, 0] + c[0, 1] + c[0, 2]) * 127.5f + c[0, 4], 0.1f)
  }

  @Test fun `a series' mode is read, whatever is there`() {
    assertEquals("webtoon", modeOf("""{"mode":"webtoon"}"""))
    assertNull(modeOf("""{"mode":"sideways"}"""))
    assertNull(modeOf(null))
  }

  @Test fun `where the person was is kept as text and back`() {
    val at: Spot = Spot.Remote("123", Manga("/x", "X"), 5)
    assertEquals(at, json.decodeFromString(Spot.serializer(), json.encodeToString(Spot.serializer(), at)))
  }

  @Test fun `a JPEG XL picture is known by its first bytes`() {
    fun of(vararg b: Int) = isJxl(okio.Buffer().write(ByteArray(b.size) { b[it].toByte() }))
    assertTrue(of(0xff, 0x0a, 1, 2))
    assertTrue(of(0, 0, 0, 0x0c, 0x4a, 0x58, 0x4c, 0x20, 0x0d))
    assertFalse(of(0xff, 0xd8, 0xff))
    assertFalse(of(0xff))
  }

  @Test fun `an eraser takes the line it touches`() {
    val line = Stroke(0, 100, intArrayOf(1000, 1000, 9000, 1000))
    assertTrue(line.touched(500f, 105f, 5f, 1000f, 1000f))
    assertFalse(line.touched(500f, 130f, 5f, 1000f, 1000f))
    assertFalse(line.touched(50f, 100f, 5f, 1000f, 1000f))
    assertTrue(Stroke(0, 100, intArrayOf(5000, 5000)).touched(500f, 505f, 5f, 1000f, 1000f))
    val note = ChapterNotes(1, "A", "B", 5, mapOf(3 to listOf(line)))
    val back = json.decodeFromString<ChapterNotes>(json.encodeToString(note))
    assertEquals(listOf(1000, 1000, 9000, 1000), back.pages[3]!![0].points.toList())
  }

  @Test fun `the later writing on a page stays`() {
    val line = Stroke(0, 100, intArrayOf(1, 1))
    val mine = ChapterNotes(1, "A", "B").wrote(3, listOf(line), 5_000)
    assertEquals(setOf(3), mine.unsent)
    fun other(at: Long, strokes: List<Stroke>) = SentNotes(1, 9, 3, at, strokes, "B", 1, "A")
    assertEquals(mine, mine.with(other(4_000, emptyList())))
    val wiped = mine.with(other(6_000, emptyList()))
    assertEquals(emptyMap<Int, List<Stroke>>() to emptySet<Int>(), wiped.pages to wiped.unsent)
    // This device's clock is behind: what is written after still counts as later.
    assertEquals(6_001L, wiped.wrote(3, listOf(line), 5_500).stamps[3])
    assertEquals("A", (null as ChapterNotes?).with(other(1, listOf(line))).title)
  }

  @Test fun `a note lies on the whole page, also where half of it is seen`() {
    val at = Offset(10f, 0f)
    val two = onScreen(Leaf(listOf(4, 5)), listOf(0.5f, 0.5f), at, Size(100f, 100f), rtl = true)
    assertEquals(listOf(5 to 10f, 4 to 60f), two.map { it.page to it.at.x })
    // The first half from right to left is the right one: the page begins further left.
    val half = onScreen(Leaf(listOf(4), 0), listOf(2f), at, Size(100f, 100f), rtl = true).single()
    assertEquals(Offset(-90f, 0f) to Size(200f, 100f), half.at to half.size)
    assertEquals(5000 to 5000, half.x(Offset(10f, 50f)) to half.y(Offset(10f, 50f)))
  }

  @Test fun `an AVIF picture is known by its first bytes`() {
    fun of(text: String) = isAvif(okio.Buffer().writeInt(28).writeUtf8(text))
    assertTrue(of("ftypavif"))
    assertTrue(of("ftypavis"))
    assertFalse(of("ftypmp42"))
    assertFalse(of("ftyp"))
  }

  @Test fun `a page is made smaller, never larger`() {
    assertEquals(1500 to 2250, shrunk(2000, 3000, 1500, null))
    assertEquals(667 to 1000, shrunk(2000, 3000, 1500, 1000))
    assertEquals(200 to 300, shrunk(200, 300, 1500, null))
  }

  @Test fun `pages are asked in few widths`() {
    assertEquals(1200, pageWidth(1080))
    assertEquals(2400, pageWidth(5000))
    assertEquals(200, pageWidth(0))
  }

  @Test fun `a touchscreen that says it takes a pen is not a pen`() {
    val (finger, pen) = InputDevice.SOURCE_TOUCHSCREEN to InputDevice.SOURCE_STYLUS
    assertFalse(penAmong(listOf(InputDevice.SOURCE_KEYBOARD, finger or pen), boox = false))
    assertFalse(penAmong(listOf(finger), boox = true))
    assertTrue(penAmong(listOf(finger, pen), boox = false))
    assertTrue(penAmong(listOf(finger or pen), boox = true))
  }
}
