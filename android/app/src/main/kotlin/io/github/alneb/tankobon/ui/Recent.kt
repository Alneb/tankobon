package io.github.alneb.tankobon.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.alneb.tankobon.Eink
import io.github.alneb.tankobon.Event
import io.github.alneb.tankobon.Events
import io.github.alneb.tankobon.UpdateStatus
import java.io.IOException
import kotlinx.coroutines.delay

/** Chapters by day. `folded`: several of one series on a day are one row, until it is tapped. */
@Composable
private fun Days(nav: Nav, answer: Answer<Events>, empty: String, folded: Boolean, top: @Composable () -> Unit = {}, end: @Composable RowScope.(Event) -> Unit) = Answered(answer) { all ->
  val list = rememberLazyListState()
  var opened by rememberSaveable { mutableStateOf(emptyList<String>()) }
  val days = remember(all) { all.chapters.groupBy { day(it.at) } }
  val content: @Composable () -> Unit = {
    Box(Modifier.fillMaxSize()) {
      LazyColumn(Modifier.fillMaxSize(), list, flingBehavior = calmFling()) {
        item { top() }
        if (all.chapters.isEmpty()) item { Empty(empty) }
        for ((day, events) in days) {
          item(key = "$day") { Label(dayName(day)) }
          val groups = if (folded) events.groupBy { it.seriesId }.values.toList() else events.map { listOf(it) }
          for (group in groups) {
            val key = "$day ${group[0].seriesId}"
            if (group.size > 1 && key !in opened) {
              item(key = key) {
                Row1(group[0], group[0].series, many(group.size, "chapter") + ", " + group.last().short() + " to " + group[0].short(), group.all { it.read }, { nav.go(Spot.Series(group[0].seriesId)) }, { opened = opened + key }) {
                  Icon(Pic.DOWN, "Show them", colour = colours.muted)
                }
              }
            } else {
              items(group, { "$day ${it.chapterId}" }) { e ->
                Row1(e, e.series, e.chapter, e.read, { nav.go(Spot.Series(e.seriesId)) }, { nav.go(Spot.Read(e.seriesId, e.resume ?: e.chapterId)) }) { end(e) }
              }
            }
          }
        }
      }
      Paging(list, Modifier.align(Alignment.BottomEnd)) { list.page(it) }
    }
  }
  if (Eink.on) content() else PullToRefreshBox(answer.loading && answer.value != null, { answer.again() }) { content() }
}

private fun Event.short() = numberLabel ?: chapter

@Composable
private fun Row1(e: Event, title: String, under: String, read: Boolean, series: () -> Unit, open: () -> Unit, end: @Composable RowScope.() -> Unit) = Row(
  Modifier.fillMaxWidth().background(colours.panel).clickable(onClick = open).padding(horizontal = 16.dp, vertical = 7.dp),
  Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
) {
  Cover(coverUrl(e.seriesId, 60.dp), "The series", Modifier.size(40.dp, 58.dp).clickable(onClick = series))
  Column(Modifier.weight(1f)) {
    Text(title, color = if (read) colours.faint else colours.ink, fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    Small(under)
  }
  end()
}

@Composable
fun UpdatesScreen(nav: Nav) {
  val app = app
  val path = "/api/updates?limit=300"
  val events = rememberAnswer("updates", kept = { app.net.kept<Events>(path) }) { app.net.getKept<Events>(path) }
  var status by remember { mutableStateOf<UpdateStatus?>(null) }
  var troubles by rememberSaveable { mutableStateOf(false) }
  val offline by app.net.offline.collectAsStateWithLifecycle()
  LaunchedEffect(events.value) {
    // Seen here is told: no notification of it later.
    events.value?.chapters?.maxOfOrNull { it.at }?.let { app.prefs.toldOf = maxOf(it, app.prefs.toldOf) }
    if (events.value != null && !app.prefs.guest && !offline) quietly { app.net.post("/api/updates/seen") }
  }
  if (!app.prefs.guest) {
    LaunchedEffect(Unit) {
      var ran = false
      while (true) {
        quietly { status = app.net.get<UpdateStatus>("/api/library/update") }
        val runs = status?.running != null
        if (ran && !runs) events.again()
        ran = runs
        delay(if (!runs) 20_000 else if (Eink.on) 6_000 else 1_500)
      }
    }
  }
  Column(Modifier.fillMaxSize()) {
    Bar("Updates", under = if (offline) "Offline: as last seen" else null) {
      if (!app.prefs.guest) {
        val runs = status?.running != null
        PicButton(if (runs) Pic.CLOSE else Pic.REFRESH, if (runs) "Stop looking" else "Look for new chapters") {
          app.scope.attempt(app) {
            if (runs) app.net.delete("/api/library/update") else app.net.post("/api/library/update")
            status = app.net.get("/api/library/update")
          }
        }
      }
    }
    Days(nav, events, "No new chapters yet.", folded = true, top = {
      val s = status
      val run = s?.running
      if (run != null) {
        Line("Looking for new chapters", "${run.done} of ${run.total}" + (run.current.firstOrNull()?.let { " · $it" } ?: "") + if (run.newChapters > 0) " · ${run.newChapters} new" else "", pic = Pic.UPDATES)
      } else if (s?.last != null) {
        val bad = s.last.errors.size
        Line(
          "Looked ${moment(s.last.finishedAt)}", listOfNotNull(many(s.last.newChapters, "new chapter"), many(bad, "problem").takeIf { bad > 0 }, s.nextRun?.let { "again ${moment(it)}" }).joinToString(" · "),
          pic = Pic.UPDATES, onClick = if (bad > 0) { { troubles = true } } else null,
        )
      }
      Rule()
    }) { if (it.read) Small("read") }
  }
  if (troubles) {
    Sheet({ troubles = false }, "Problems") {
      for (t in status?.last?.errors.orEmpty()) Line(t.title, "${t.sourceName}: ${t.error}", onClick = { troubles = false; nav.go(Spot.Series(t.seriesId)) })
    }
  }
}

/** Asks for something nobody waits for. */
suspend fun quietly(what: suspend () -> Unit) {
  try {
    what()
  } catch (_: IOException) {
    // Next time.
  } catch (_: io.github.alneb.tankobon.Refused) {
    // The same.
  } catch (_: io.github.alneb.tankobon.SignedOut) {
    // The screen says so.
  } catch (_: IllegalArgumentException) {
    // An answer of another version.
  }
}

@Composable
fun HistoryScreen(nav: Nav) {
  val app = app
  val events = rememberAnswer("history", kept = { app.net.kept<Events>("/api/history") }) { app.net.getKept<Events>("/api/history") }
  val offline by app.net.offline.collectAsStateWithLifecycle()
  var clearing by rememberSaveable { mutableStateOf(false) }
  var forget by remember { mutableStateOf<Event?>(null) }
  Column(Modifier.fillMaxSize()) {
    Bar("History", under = if (offline) "Offline: as last seen" else null) {
      if (!app.prefs.guest) PicButton(Pic.TRASH, "Clear the history") { clearing = true }
    }
    Days(nav, events, "What you read shows here.", folded = false) { e ->
      Small(moment(e.at).takeIf { day(e.at) == java.time.LocalDate.now() }.orEmpty())
      if (!app.prefs.guest) PicButton(Pic.CLOSE, "Take out of the history", colour = colours.muted) { forget = e }
    }
  }
  if (clearing) Ask("Clear the history?", "What you read stays read; only the list goes.", "Clear", { clearing = false }) {
    app.scope.attempt(app) { app.net.delete("/api/history"); events.again() }
  }
  forget?.let { e ->
    Ask("Take ${e.series} out?", "All its chapters leave the history. What you read stays read.", "Take out", { forget = null }) {
      app.scope.attempt(app) { app.net.delete("/api/history/${e.seriesId}"); events.again() }
    }
  }
}
