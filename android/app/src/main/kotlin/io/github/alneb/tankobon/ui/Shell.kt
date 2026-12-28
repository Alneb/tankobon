package io.github.alneb.tankobon.ui

import android.Manifest
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.alneb.tankobon.Eink
import io.github.alneb.tankobon.Manga
import io.github.alneb.tankobon.json
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.serialization.Serializable

enum class Home(val says: String, val pic: Pic) {
  LIBRARY("Library", Pic.LIBRARY), UPDATES("Updates", Pic.UPDATES), HISTORY("History", Pic.HISTORY), BROWSE("Browse", Pic.BROWSE), MORE("More", Pic.MORE),
}

/** Where the person can be. */
@Serializable
sealed interface Spot {
  @Serializable data class At(val home: Home) : Spot
  @Serializable data class Series(val id: Long) : Spot
  /** `end`: from its last page, coming back from the next chapter. `page`: to look at that one.
   *  `opened`: which visit this is; the chapter changes as the person reads on. */
  @Serializable data class Read(val series: Long, val chapter: Long, val end: Boolean = false, val page: Int? = null, val opened: Long = System.nanoTime()) : Spot
  @Serializable data class Source(val id: String, val name: String, val latest: Boolean = false) : Spot
  /** `move`: a series looked for elsewhere, to move it there. */
  @Serializable data class Search(val query: String = "", val move: Long? = null) : Spot
  @Serializable data class Remote(val source: String, val manga: Manga, val move: Long? = null) : Spot
  @Serializable data object Chapters : Spot
  @Serializable data object Notes : Spot
  @Serializable data object Extensions : Spot
  @Serializable data object Categories : Spot
  @Serializable data object Shares : Spot
  @Serializable data object Settings : Spot
  @Serializable data object ServerSettings : Spot
}

/** The screens on top of each other, the last one shown. */
class Nav(val stack: SnapshotStateList<Spot>) {
  fun go(to: Spot) {
    val last = stack.last()
    // Tapped twice.
    if (last == to || (last is Spot.Read && to is Spot.Read)) return
    stack += to
  }

  fun back() {
    if (stack.size > 1) stack.removeAt(stack.lastIndex)
  }

  fun home(to: Home) {
    stack.clear()
    stack += Spot.At(to)
  }

  /** The reader went on to another chapter by itself; not when the person has just left it. */
  fun follow(to: Spot.Read) {
    if ((stack.last() as? Spot.Read)?.opened == to.opened) swap(to)
  }

  /** In place of this one: the next chapter does not pile up on the last. */
  fun swap(to: Spot) {
    stack[stack.lastIndex] = to
  }
}

private val SAVED = listSaver<Nav, String>(
  { nav -> nav.stack.map { json.encodeToString(Spot.serializer(), it) } },
  { all -> Nav(mutableStateListOf<Spot>().apply { all.mapTo(this) { json.decodeFromString(Spot.serializer(), it) } }) },
)

@Composable
fun Shell(toUpdates: MutableStateFlow<Boolean>) {
  val app = app
  Box(Modifier.fillMaxSize().background(colours.page)) {
    if (app.prefs.server == null) SignIn() else Inside(toUpdates)
    Said()
  }
}

/** Something short at the bottom, for a while. */
@Composable
private fun Said() {
  val app = app
  val said by app.said.collectAsStateWithLifecycle()
  val text = said ?: return
  LaunchedEffect(text) {
    delay(5_000)
    app.said.value = null
  }
  Box(Modifier.fillMaxSize().systemBarsPadding().padding(16.dp).padding(bottom = 64.dp), Alignment.BottomCenter) {
    Text(
      text, Modifier.background(colours.ink, RoundedCornerShape(4.dp)).clickable { app.said.value = null }.padding(horizontal = 16.dp, vertical = 12.dp),
      color = colours.panel, fontSize = 14.sp,
    )
  }
}

@Composable
private fun Inside(toUpdates: MutableStateFlow<Boolean>) {
  val app = app
  val nav = rememberSaveable(saver = SAVED) { Nav(mutableStateListOf(Spot.At(Home.LIBRARY))) }
  val wants by toUpdates.collectAsStateWithLifecycle()
  val signedOut by app.net.signedOut.collectAsStateWithLifecycle()
  LaunchedEffect(wants) {
    if (wants) {
      nav.home(Home.UPDATES)
      toUpdates.value = false
    }
  }
  MayNotify()
  BackHandler(nav.stack.size > 1) { nav.back() }
  BackHandler(nav.stack.size == 1 && nav.stack[0] != Spot.At(Home.LIBRARY)) { nav.home(Home.LIBRARY) }
  val place = nav.stack.last()
  if (place !is Spot.Read) Arrived(place)
  val view = androidx.compose.ui.platform.LocalView.current
  // Pages full of ink on one side, covers on the other.
  LaunchedEffect(place is Spot.Read) { Eink.arrived(view) }
  // Each keeps how far it was scrolled, for as long as it is in the stack.
  val held = rememberSaveableStateHolder()
  val key = if (place is Spot.Read) "read ${place.opened}" else "${nav.stack.lastIndex} $place"
  val show: @Composable () -> Unit = { held.SaveableStateProvider(key) { Screen(nav, place) } }
  if (place !is Spot.At) return show()
  val homes = Home.entries.filter { !app.prefs.guest || (it != Home.BROWSE && it != Home.HISTORY) }
  BoxWithConstraints {
    if (maxWidth >= 600.dp) {
      Row {
        Column(Modifier.background(colours.panel).fillMaxHeight().systemBarsPadding().width(84.dp), Arrangement.spacedBy(4.dp, Alignment.CenterVertically)) {
          homes.forEach { HomeButton(it, it == place.home, Modifier.fillMaxWidth()) { nav.home(it) } }
        }
        Box(Modifier.width(1.dp).fillMaxHeight().background(colours.soft))
        Column(Modifier.weight(1f)) {
          if (signedOut) SignInAgain()
          show()
        }
      }
    } else {
      Column {
        if (signedOut) SignInAgain()
        Box(Modifier.weight(1f)) { show() }
        Rule()
        Row(Modifier.background(colours.panel).navigationBarsPadding()) {
          homes.forEach { HomeButton(it, it == place.home, Modifier.weight(1f)) { nav.home(it) } }
        }
      }
    }
  }
}

@Composable
private fun HomeButton(home: Home, on: Boolean, modifier: Modifier, go: () -> Unit) = Column(
  modifier.height(60.dp).clickable(role = Role.Tab, onClick = go).semantics { selected = on }, Arrangement.Center, Alignment.CenterHorizontally,
) {
  Icon(home.pic, null, colour = if (on) colours.accent else colours.muted)
  Text(home.says, color = if (on) colours.accent else colours.muted, fontSize = 11.5.sp, fontWeight = if (on) FontWeight.SemiBold else FontWeight.Normal)
  // Black on black says nothing on e-ink.
  if (Eink.on) Box(Modifier.size(20.dp, 2.dp).background(if (on) colours.ink else colours.panel))
}

/** Asked for once there is something to tell. */
@Composable
private fun MayNotify() {
  val app = app
  if (Build.VERSION.SDK_INT < 33) return
  var asked by rememberSaveable { mutableStateOf(false) }
  val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
  LaunchedEffect(Unit) {
    if (!asked && app.prefs.notices && !app.mayNotify()) {
      asked = true
      ask.launch(Manifest.permission.POST_NOTIFICATIONS)
    }
  }
}

@Composable
private fun Screen(nav: Nav, place: Spot) = when (place) {
  is Spot.At -> when (place.home) {
    Home.LIBRARY -> LibraryScreen(nav)
    Home.UPDATES -> UpdatesScreen(nav)
    Home.HISTORY -> HistoryScreen(nav)
    Home.BROWSE -> BrowseScreen(nav)
    Home.MORE -> MoreScreen(nav)
  }
  is Spot.Series -> SeriesScreen(nav, place.id)
  is Spot.Read -> ReaderScreen(nav, place)
  is Spot.Source -> SourceScreen(nav, place)
  is Spot.Search -> SearchScreen(nav, place)
  is Spot.Remote -> RemoteScreen(nav, place)
  Spot.Chapters -> ChaptersScreen(nav)
  Spot.Notes -> NotesScreen(nav)
  Spot.Extensions -> ExtensionsScreen(nav)
  Spot.Categories -> CategoriesScreen(nav)
  Spot.Shares -> SharesScreen(nav)
  Spot.Settings -> SettingsScreen(nav)
  Spot.ServerSettings -> ServerSettingsScreen(nav)
}
