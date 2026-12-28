package io.github.alneb.tankobon.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.FlingBehavior
import androidx.compose.foundation.gestures.ScrollScope
import androidx.compose.foundation.gestures.ScrollableDefaults
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import coil3.compose.AsyncImage
import io.github.alneb.tankobon.App
import io.github.alneb.tankobon.Eink
import io.github.alneb.tankobon.Refused
import io.github.alneb.tankobon.SignedOut
import io.github.alneb.tankobon.pageWidth
import io.github.alneb.tankobon.said
import java.io.IOException
import java.net.URLEncoder
import java.text.DateFormat
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Date
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

val app @Composable get() = LocalContext.current.applicationContext as App

fun String.encoded(): String = URLEncoder.encode(this, "UTF-8").replace("+", "%20")

/** Does `what`, and says what went wrong, if anything. */
fun CoroutineScope.attempt(app: App, what: suspend () -> Unit) = launch { troubleOf(what)?.let { app.said.value = it } }

/** Does `what`; what went wrong, for the person, or `null`. */
suspend fun troubleOf(what: suspend () -> Unit): String? = try {
  what()
  null
} catch (e: IOException) {
  e.said()
} catch (e: Refused) {
  e.said()
} catch (e: SignedOut) {
  e.said()
} catch (e: IllegalArgumentException) {
  e.said()
}

/** An answer of the server on a screen: the last one kept at once, then the new one. */
class Answer<T> {
  var value by mutableStateOf<T?>(null)
  var error by mutableStateOf<String?>(null)
  var loading by mutableStateOf(true)
  internal var round by mutableIntStateOf(0)

  fun again() {
    round++
  }
}

@Composable
fun <T> rememberAnswer(vararg keys: Any?, kept: (suspend () -> T?)? = null, fresh: suspend () -> T): Answer<T> {
  val a = remember(*keys) { Answer<T>() }
  val changes by app.changes.collectAsStateWithLifecycle()
  LaunchedEffect(a, a.round, changes) {
    a.loading = true
    if (a.value == null) a.value = kept?.invoke()
    try {
      a.value = fresh()
      a.error = null
    } catch (e: IOException) {
      a.error = e.said()
    } catch (e: Refused) {
      a.error = e.said()
    } catch (e: SignedOut) {
      a.error = e.said()
    } catch (e: IllegalArgumentException) {
      a.error = e.said()
    }
    a.loading = false
  }
  return a
}

/** The answer once there is one; until then that it comes, or why it does not. */
@Composable
fun <T> Answered(a: Answer<T>, content: @Composable (T) -> Unit) {
  val value = a.value
  when {
    value != null -> content(value)
    a.error != null -> Empty(a.error.orEmpty(), "Try again") { a.again() }
    else -> Waiting()
  }
}

/** On e-ink a word: a turning circle is a refresh for every frame. */
@Composable
fun Waiting(modifier: Modifier = Modifier.fillMaxSize(), colour: Color = colours.accent) = Box(modifier, Alignment.Center) {
  if (Eink.on) Text("Loading…", color = colour) else CircularProgressIndicator(Modifier.size(28.dp), colour, 2.5.dp)
}

@Composable
fun Empty(says: String, button: String? = null, does: () -> Unit = {}) = Column(
  Modifier.fillMaxWidth().padding(32.dp), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally,
) {
  Text(says, color = colours.muted)
  if (button != null) Push(button, onClick = does)
}

@Composable
fun Push(says: String, modifier: Modifier = Modifier, main: Boolean = false, enabled: Boolean = true, pic: Pic? = null, bad: Boolean = false, onClick: () -> Unit) {
  val c = colours
  val ink = if (!enabled) c.faint else if (main) c.onAccent else if (bad) c.bad else c.ink
  Row(
    modifier.clip(RoundedCornerShape(4.dp))
      .background(if (main && enabled) c.accent else Color.Transparent)
      .border(c.line, if (main && enabled) c.accent else if (c.dark || Eink.on) c.rule else c.soft, RoundedCornerShape(4.dp))
      .clickable(enabled, role = Role.Button, onClick = onClick)
      .heightIn(min = 42.dp).padding(horizontal = 14.dp, vertical = 8.dp),
    Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
  ) {
    if (pic != null) Icon(pic, null, colour = ink, size = 18.dp)
    Text(says, color = ink, fontWeight = FontWeight.Medium, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
  }
}

@Composable
fun PicButton(pic: Pic, says: String, modifier: Modifier = Modifier, on: Boolean = false, colour: Color? = null, onClick: () -> Unit) = Box(
  modifier.size(46.dp).clip(RoundedCornerShape(4.dp)).clickable(role = Role.Button, onClick = onClick).semantics { contentDescription = says },
  Alignment.Center,
) {
  Icon(pic, null, colour = colour ?: if (on) colours.accent else colours.ink)
  // On e-ink the accent is black, like the rest.
  if (on && Eink.on) Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 6.dp).size(18.dp, 2.dp).background(colours.ink))
}

@Composable
fun Rule() = Box(Modifier.fillMaxWidth().height(1.dp).background(colours.soft))

/** The bar over a screen. */
@Composable
fun Bar(title: String, back: (() -> Unit)? = null, under: String? = null, actions: @Composable RowScope.() -> Unit = {}) = Column(
  Modifier.background(colours.panel).statusBarsPadding(),
) {
  Row(Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
    if (back != null) PicButton(Pic.BACK, "Back", onClick = back) else Spacer(Modifier.width(12.dp))
    Column(Modifier.weight(1f)) {
      Text(title, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, color = colours.ink)
      if (under != null) Small(under)
    }
    actions()
  }
  Rule()
}

@Composable
fun Small(says: String, modifier: Modifier = Modifier, colour: Color = colours.muted, lines: Int = 1) =
  Text(says, modifier, color = colour, fontSize = 12.5.sp, lineHeight = 17.sp, maxLines = lines, overflow = TextOverflow.Ellipsis)

/** The web UI's small capitals over a part. */
@Composable
fun Label(says: String, modifier: Modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 20.dp, bottom = 6.dp)) =
  Text(says.uppercase(), modifier, color = colours.faint, fontFamily = Mono, fontSize = 11.sp, letterSpacing = 0.8.sp)

@Composable
fun Tab(says: String, on: Boolean, count: Int? = null, onClick: () -> Unit) = Column(
  Modifier.clickable(role = Role.Tab, onClick = onClick).semantics { selected = on }.padding(horizontal = 12.dp),
) {
  Row(Modifier.height(42.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
    Text(says, color = if (on) colours.ink else colours.muted, fontWeight = if (on) FontWeight.SemiBold else FontWeight.Normal, fontSize = 14.5.sp, maxLines = 1)
    if (count != null) Text("$count", color = colours.faint, fontFamily = Mono, fontSize = 11.sp)
  }
  Box(Modifier.width(24.dp).height(2.dp).background(if (on) colours.accent else Color.Transparent))
}

/** A row that opens or does something. */
@Composable
fun Line(
  title: String, under: String? = null, modifier: Modifier = Modifier, pic: Pic? = null, bad: Boolean = false,
  onHold: (() -> Unit)? = null, onClick: (() -> Unit)? = null, end: @Composable RowScope.() -> Unit = {},
) = Row(
  modifier.fillMaxWidth()
    .then(if (onClick != null) Modifier.combinedClickable(onLongClick = onHold, onClick = onClick) else Modifier)
    .heightIn(min = 54.dp).padding(horizontal = 16.dp, vertical = 9.dp),
  Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
) {
  if (pic != null) Icon(pic, null, colour = if (bad) colours.bad else colours.muted, size = 20.dp)
  Column(Modifier.weight(1f)) {
    Text(title, color = if (bad) colours.bad else colours.ink, fontSize = 15.sp, lineHeight = 20.sp)
    if (under != null) Small(under, lines = 3)
  }
  end()
}

@Composable
fun Toggle(title: String, on: Boolean, under: String? = null, set: (Boolean) -> Unit) =
  Line(title, under, onClick = { set(!on) }) { Tick(on) }

/** A switch, which slides; on e-ink a box. */
@Composable
fun Tick(on: Boolean) {
  if (!Eink.on) return Switch(on, null)
  Box(Modifier.size(24.dp).border(2.dp, colours.ink, RoundedCornerShape(4.dp)).background(if (on) colours.ink else colours.panel, RoundedCornerShape(4.dp)), Alignment.Center) {
    if (on) Icon(Pic.CHECK, null, colour = colours.panel, size = 18.dp)
  }
}

/** One of a few. */
@Composable
fun <T> Choice(title: String?, options: List<Pair<T, String>>, now: T, modifier: Modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp), pick: (T) -> Unit) =
  Column(modifier, Arrangement.spacedBy(8.dp)) {
    if (title != null) Text(title, color = colours.ink, fontSize = 15.sp)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
      for ((value, says) in options) Push(says, Modifier.semantics { selected = value == now }, main = value == now) { pick(value) }
    }
  }

/** A number between two. On e-ink two buttons: a slider under a finger is a refresh for every move. */
@Composable
fun Amount(title: String, now: Int, range: IntRange, step: Int, unit: String = " %", set: (Int) -> Unit) = Column(Modifier.padding(horizontal = 16.dp, vertical = 6.dp)) {
  Row(verticalAlignment = Alignment.CenterVertically) {
    Text(title, Modifier.weight(1f), color = colours.ink, fontSize = 15.sp)
    Text("$now$unit", color = colours.muted, fontFamily = Mono, fontSize = 13.sp)
    if (Eink.on) {
      Spacer(Modifier.width(10.dp))
      Push("−") { set((now - step).coerceIn(range)) }
      Spacer(Modifier.width(6.dp))
      Push("+") { set((now + step).coerceIn(range)) }
    }
  }
  if (!Eink.on) {
    var at by remember(now) { mutableFloatStateOf(now.toFloat()) }
    Slider(
      at, { at = it }, valueRange = range.first.toFloat()..range.last.toFloat(), steps = (range.last - range.first) / step - 1,
      onValueChangeFinished = { set(Math.round(at)) },
    )
  }
}

@Composable
fun Field(
  value: String, set: (String) -> Unit, hint: String, modifier: Modifier = Modifier.fillMaxWidth(), secret: Boolean = false,
  type: KeyboardType = KeyboardType.Text, action: ImeAction = ImeAction.Done, done: () -> Unit = {},
) = BasicTextField(
  value, set, modifier, singleLine = true,
  textStyle = TextStyle(color = colours.ink, fontFamily = Sans, fontSize = 15.sp), cursorBrush = SolidColor(colours.accent),
  visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
  keyboardOptions = KeyboardOptions(keyboardType = type, imeAction = action, autoCorrectEnabled = type == KeyboardType.Text && !secret),
  keyboardActions = KeyboardActions(onAny = { done() }),
  decorationBox = { inner ->
    Box(
      Modifier.border(colours.line, if (colours.dark || Eink.on) colours.rule else colours.faint, RoundedCornerShape(4.dp)).padding(horizontal = 12.dp, vertical = 11.dp),
    ) {
      if (value.isEmpty()) Text(hint, color = colours.faint, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
      inner()
    }
  },
)

/** Something over the lower part of the screen. On e-ink it stands there at once, in a frame, with nothing dimmed. */
@Composable
fun Sheet(close: () -> Unit, title: String? = null, content: @Composable ColumnScope.() -> Unit) {
  val inside: @Composable ColumnScope.() -> Unit = {
    if (title != null) Text(title, Modifier.padding(horizontal = 16.dp, vertical = 10.dp), color = colours.ink, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
    Column(Modifier.verticalScroll(rememberScrollState(), flingBehavior = calmFling()).padding(bottom = 12.dp)) { content() }
  }
  if (Eink.on) {
    Dialog(close, DialogProperties(usePlatformDefaultWidth = false)) {
      val view = LocalView.current
      LaunchedEffect(view) { (view.parent as? androidx.compose.ui.window.DialogWindowProvider)?.window?.run { setDimAmount(0f); setWindowAnimations(0) } }
      Box(Modifier.fillMaxSize().clickable(null, null, onClick = close), Alignment.BottomCenter) {
        Column(
          Modifier.fillMaxWidth().heightIn(max = 620.dp).background(colours.panel).border(2.dp, colours.ink)
            .clickable(null, null) {}.padding(2.dp).navigationBarsPadding(),
        ) { inside() }
      }
    }
  } else {
    ModalBottomSheet(close, sheetState = rememberModalBottomSheetState(true), containerColor = colours.panel, content = inside)
  }
}

/** Asks before something that cannot be taken back. */
@Composable
fun Ask(title: String, says: String, yes: String, close: () -> Unit, does: () -> Unit) = AlertDialog(
  close, { Push(yes, bad = true) { close(); does() } }, dismissButton = { Push("Cancel", onClick = close) },
  title = { Text(title) }, text = { Text(says, color = colours.muted) }, containerColor = colours.panel, tonalElevation = 0.dp,
  modifier = if (Eink.on) Modifier.border(2.dp, colours.ink, RoundedCornerShape(8.dp)) else Modifier,
)

/** Asks for a line of text. */
@Composable
fun AskText(title: String, start: String, hint: String, yes: String, close: () -> Unit, does: (String) -> Unit) {
  var text by rememberSaveable { mutableStateOf(start) }
  fun go() {
    if (text.isNotBlank()) {
      close()
      does(text.trim())
    }
  }
  AlertDialog(
    close, { Push(yes, main = true, enabled = text.isNotBlank(), onClick = ::go) }, dismissButton = { Push("Cancel", onClick = close) },
    title = { Text(title) }, text = { Field(text, { text = it }, hint, done = ::go) }, containerColor = colours.panel, tonalElevation = 0.dp,
    modifier = if (Eink.on) Modifier.border(2.dp, colours.ink, RoundedCornerShape(8.dp)) else Modifier,
  )
}

private object Stops : FlingBehavior {
  override suspend fun ScrollScope.performFling(initialVelocity: Float) = 0f
}

/** On e-ink a list stops where the finger leaves it. */
@Composable
fun calmFling(): FlingBehavior = if (Eink.on) Stops else ScrollableDefaults.flingBehavior()

/** On e-ink the screen draws fast while `list` moves and properly once it rests, and two buttons go a screen at a time,
 *  which moves nothing at all. */
@Composable
fun Paging(list: ScrollableState, modifier: Modifier = Modifier, by: suspend (Int) -> Unit) {
  if (!Eink.on) return
  val view = LocalView.current
  val scope = rememberCoroutineScope()
  LaunchedEffect(list) { snapshotFlow { list.isScrollInProgress }.drop(1).collect { Eink.moving(view, it) } }
  if (!list.canScrollBackward && !list.canScrollForward) return
  Column(modifier.padding(12.dp), Arrangement.spacedBy(8.dp)) {
    for ((pic, says, way) in listOf(Triple(Pic.UP, "A screen up", -1), Triple(Pic.DOWN, "A screen down", 1))) {
      val can = if (way < 0) list.canScrollBackward else list.canScrollForward
      Box(
        Modifier.size(46.dp).background(colours.panel, RoundedCornerShape(4.dp)).border(1.5.dp, if (can) colours.ink else colours.soft, RoundedCornerShape(4.dp))
          .clickable(can, role = Role.Button) {
            scope.launch {
              by(way)
              Eink.settle(view)
            }
          }.semantics { contentDescription = says },
        Alignment.Center,
      ) { Icon(pic, null, colour = if (can) colours.ink else colours.soft) }
    }
  }
}

/** A new screen on e-ink takes the ghost of the last one with it. */
@Composable
fun Arrived(key: Any?) {
  val view = LocalView.current
  LaunchedEffect(key) { Eink.turned(view) }
}

@Composable
fun Cover(url: String, says: String?, modifier: Modifier) = AsyncImage(
  url, says, modifier.clip(RoundedCornerShape(3.dp)).background(colours.soft), contentScale = androidx.compose.ui.layout.ContentScale.Crop,
)

@Composable
fun coverUrl(series: Long, width: Dp): String {
  val px = with(androidx.compose.ui.platform.LocalDensity.current) { width.roundToPx() }
  val app = app
  return app.net.url("/api/series/$series/cover?w=${pageWidth(px).coerceAtMost(1200)}&v=a${app.prefs.covers}")
}

@Composable
fun thumbUrl(source: String, url: String?): String? =
  url?.takeIf { it.isNotEmpty() }?.let { app.net.url("/api/sources/$source/thumb?w=400&url=${it.encoded()}") }

/** Closes what is open over a screen before the screen itself. */
@Composable
fun BackCloses(open: Boolean, close: () -> Unit) = BackHandler(open, close)

private val ZONE get() = ZoneId.systemDefault()

fun day(seconds: Long): LocalDate = Instant.ofEpochSecond(seconds).atZone(ZONE).toLocalDate()

/** The day over a list. */
fun dayName(d: LocalDate): String = when (d) {
  LocalDate.now() -> "Today"
  LocalDate.now().minusDays(1) -> "Yesterday"
  else -> d.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM))
}

/** Today's time, else the day. */
fun moment(seconds: Long?): String = when {
  seconds == null || seconds <= 0 -> ""
  day(seconds) == LocalDate.now() -> DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(seconds * 1000))
  else -> day(seconds).format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM))
}

fun size(bytes: Long): String = if (bytes >= 1L shl 30) "%.1f GB".format(bytes / 1e9) else "${bytes / 1_000_000} MB"

fun many(n: Int, one: String, more: String = one + "s") = if (n == 1) "1 $one" else "$n $more"
