package io.github.alneb.tankobon

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import kotlinx.serialization.Serializable

/** How the reader shows pages on this phone. The reading mode itself can belong to a series. */
@Serializable
data class ReaderPrefs(
  val mode: String = "rtl",
  /** `screen` or `width`. */
  val fit: String = "screen",
  /** `black`, `grey`, `white`. */
  val ground: String = if (Eink.on) "white" else "black",
  val taps: String = "auto",
  val mirror: Boolean = false,
  /** Two pages side by side: `auto` (when the screen is wide), `on`, `off`. */
  val spread: String = "auto",
  val coverAlone: Boolean = true,
  val split: Boolean = false,
  val number: Boolean = true,
  val crop: Boolean = false,
  val grey: Boolean = false,
  val invert: Boolean = false,
  /** Percent. */
  val brightness: Int = 100,
  /** Percent of the width left empty at each side of a strip. */
  val margin: Int = 0,
  val awake: Boolean = true,
  val animate: Boolean = true,
  val volumeKeys: Boolean = Eink.on,
  /** E-ink: a calm refresh every so many turns; 0: never. */
  val refresh: Int = 1,
  /** Percent: a colour e-ink screen is pale, a grey one flat. */
  val contrast: Int = 100,
  val colour: Int = 100,
  /** A page of its own between two chapters. */
  val stop: Boolean = false,
  val penColour: Int? = null,
  /** In ten-thousandths of a page's width. */
  val penWidth: Int = 40,
  /** `null`: as long as no pen was seen. */
  val fingerWrites: Boolean? = null,
)

@Serializable
data class LibraryView(
  /** `title`, `read`, `latest`, `added`, `unread`, `chapters`. */
  val sort: String = "title",
  val desc: Boolean = false,
  val unread: Int = 0,
  val downloaded: Int = 0,
  val started: Int = 0,
  val completed: Int = 0,
  /** `grid`, `list`, `covers`. */
  val show: String = "grid",
  val size: Int = 110,
)

/** This phone's own settings. Each can be read while drawing, and draws again when it changes. */
class Prefs(context: Context) {
  private val kept = context.getSharedPreferences("tankobon", Context.MODE_PRIVATE)

  private inner class Text(private val key: String) {
    var value by mutableStateOf(kept.getString(key, null))
      private set

    fun set(new: String?) {
      value = new
      kept.edit { if (new == null) remove(key) else putString(key, new) }
    }
  }

  private inner class Flag(private val key: String, default: Boolean) {
    var value by mutableStateOf(kept.getBoolean(key, default))
      private set

    fun set(new: Boolean) {
      value = new
      kept.edit { putBoolean(key, new) }
    }
  }

  private val serverText = Text("server")
  private val tokenText = Text("token")
  private val accessText = Text("access")
  private val readerText = Text("reader")
  private val libraryText = Text("library")
  private val langsText = Text("langs")
  private val themeText = Text("theme")
  private val incognitoFlag = Flag("incognito", false)
  private val wifiFlag = Flag("wifi", true)
  private val einkText = Text("eink")
  private val tidyFlag = Flag("tidy", false)
  private val aheadText = Text("ahead")
  private val coversText = Text("covers")
  private val noticeFlag = Flag("notices", true)
  private val penFlag = Flag("pen", false)

  init {
    Eink.choice = eink
  }

  /** The server's address without a slash after it, once the person is in. */
  var server get() = serverText.value; set(v) = serverText.set(v)
  /** An app token of the sign-in proxy, for whoever uses one instead of its page. */
  var token get() = tokenText.value; set(v) = tokenText.set(v)
  /** `full`, or `read` for a guest, whose reading stays on the phone. */
  var access get() = accessText.value ?: "full"; set(v) = accessText.set(v)
  val guest get() = access == "read"
  /** `system`, `light`, `dark`. */
  var theme get() = themeText.value ?: "system"; set(v) = themeText.set(v)
  /** Whether this is an e-ink screen: `auto`, `on`, `off`. */
  var eink: String
    get() = einkText.value ?: "auto"
    set(v) {
      einkText.set(v)
      Eink.choice = v
    }
  var incognito get() = incognitoFlag.value; set(v) = incognitoFlag.set(v)
  /** Chapters come to the phone over Wi-Fi only. */
  var wifiOnly get() = wifiFlag.value; set(v) = wifiFlag.set(v)
  /** A chapter kept here goes once it is read. */
  var tidy get() = tidyFlag.value; set(v) = tidyFlag.set(v)
  /** How many unread chapters after a kept one are fetched when it is finished. */
  var ahead: Int
    get() = aheadText.value?.toIntOrNull() ?: 0
    set(v) = aheadText.set(v.toString())
  /** Goes up when covers may have changed, so that the ones kept are let go. */
  var covers: Int
    get() = coversText.value?.toIntOrNull() ?: 1
    set(v) = coversText.set(v.toString())
  var notices get() = noticeFlag.value; set(v) = noticeFlag.set(v)

  /** A pen has touched or hovered over the screen once. */
  var penSeen get() = penFlag.value; set(v) = penFlag.set(v)

  var reader: ReaderPrefs
    get() = parse(readerText.value) ?: ReaderPrefs()
    set(v) = readerText.set(json.encodeToString(ReaderPrefs.serializer(), v))
  var library: LibraryView
    get() = parse(libraryText.value) ?: LibraryView()
    set(v) = libraryText.set(json.encodeToString(LibraryView.serializer(), v))

  /** The languages whose sources are shown; `null`: the phone's own and English. */
  var langs: Set<String>?
    get() = langsText.value?.split(',')?.filter { it.isNotEmpty() }?.toSet()
    set(v) = langsText.set(v?.joinToString(","))

  /** The arrival of the newest chapter told of. */
  var toldOf: Long
    get() = kept.getLong("told", 0)
    set(v) = kept.edit { putLong("told", v) }

  /** The last change to notes on the server this device knows of. */
  var notesSeen: Long
    get() = kept.getLong("notes", 0)
    set(v) = kept.edit { putLong("notes", v) }

  private inline fun <reified T> parse(text: String?): T? = text?.let { runCatching { json.decodeFromString<T>(it) }.getOrNull() }
}
