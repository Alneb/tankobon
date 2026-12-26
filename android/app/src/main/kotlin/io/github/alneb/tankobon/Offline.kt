package io.github.alneb.tankobon

import android.app.ForegroundServiceStartNotAllowedException
import android.app.NotificationManager
import android.content.Context
import android.content.pm.ServiceInfo
import androidx.core.app.NotificationCompat
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.io.File
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable

/** A chapter on this phone, or on its way here. */
@Serializable
data class HeldChapter(
  val chapter: Long,
  val name: String,
  val series: Long,
  val title: String,
  val pages: Int = 0,
  val bytes: Long = 0,
  /** Why it could not be fetched. */
  val error: String? = null,
)

/** The chapters kept on this phone, to read without the server: a folder each, its pages by number. */
class Offline(private val context: Context, private val net: Net, private val prefs: Prefs) {
  private val root = File(context.filesDir, "chapters")
  private val waiting = File(context.filesDir, "waiting.json")

  val here = MutableStateFlow<Map<Long, HeldChapter>>(emptyMap())
  val queue = MutableStateFlow<List<HeldChapter>>(emptyList())

  /** The one being fetched, and how much of it is here, 0 to 1. */
  val fetching = MutableStateFlow<Pair<Long, Float>?>(null)

  suspend fun load() = withContext(Dispatchers.IO) {
    here.value = root.listFiles().orEmpty().mapNotNull { dir ->
      runCatching { json.decodeFromString<HeldChapter>(File(dir, "chapter.json").readText()) }.getOrNull()
    }.associateBy { it.chapter }
    queue.value = runCatching { json.decodeFromString<List<HeldChapter>>(waiting.readText()) }.getOrNull().orEmpty()
    if (queue.value.any { it.error == null }) work()
  }

  private fun dir(chapter: Long) = File(root, "$chapter")

  /** A page on this phone, if the chapter is. */
  fun page(chapter: Long, n: Int): File? = if (chapter in here.value) File(dir(chapter), "$n") else null

  private suspend fun change(how: (List<HeldChapter>) -> List<HeldChapter>) = withContext(Dispatchers.IO) {
    synchronized(waiting) {
      queue.value = how(queue.value)
      waiting.writeWhole(json.encodeToString(queue.value))
    }
  }

  suspend fun want(page: SeriesPage, chapters: Collection<Chapter>) {
    val new = chapters.filter { it.id !in here.value }.map { HeldChapter(it.id, it.name, page.series.id, page.series.title) }
    if (new.isEmpty()) return
    change { old -> old.filter { o -> new.none { it.chapter == o.chapter } } + new }
    work()
  }

  suspend fun again() {
    change { all -> all.map { it.copy(error = null) } }
    work()
  }

  suspend fun drop(chapters: Collection<Long>) {
    change { all -> all.filter { it.chapter !in chapters } }
    withContext(Dispatchers.IO) { chapters.forEach { dir(it).deleteRecursively() } }
    here.update { it - chapters.toSet() }
  }

  suspend fun dropAll() = drop(here.value.keys + queue.value.map { it.chapter })

  /** A chapter kept here was finished: the next ones come, and it goes, as the settings say. */
  suspend fun finished(page: SeriesPage, chapter: Long) {
    if (chapter !in here.value) return
    if (prefs.ahead > 0) {
      val at = page.chapters.indexOfFirst { it.id == chapter }
      val next = page.chapters.drop(at + 1).shown(ChapterView.of(page.series.chapterView).copy(downloaded = 0), ordered = false)
      want(page, next.filter { !it.read }.take(prefs.ahead))
    }
    if (prefs.tidy) drop(listOf(chapter))
  }

  fun work() {
    val net = if (prefs.wifiOnly) NetworkType.UNMETERED else NetworkType.CONNECTED
    val work = OneTimeWorkRequestBuilder<FetchWorker>().setConstraints(Constraints.Builder().setRequiredNetworkType(net).build()).build()
    WorkManager.getInstance(context).enqueueUniqueWork("chapters", ExistingWorkPolicy.APPEND_OR_REPLACE, work)
  }

  /** Fetches all that waits, one chapter after the other. */
  suspend fun fetchAll(told: suspend (HeldChapter, Int, Int) -> Unit) {
    while (true) {
      val next = queue.value.firstOrNull { it.error == null } ?: break
      val error = try {
        fetch(next, told)
        null
      } catch (e: Refused) {
        e.said()
      } finally {
        fetching.value = null
      }
      change { all -> if (error == null) all.filter { it.chapter != next.chapter } else all.map { if (it.chapter == next.chapter) it.copy(error = error) else it } }
    }
  }

  private suspend fun fetch(c: HeldChapter, told: suspend (HeldChapter, Int, Int) -> Unit) = coroutineScope {
    val count = net.get<Pages>("/api/chapters/${c.chapter}/pages").count
    val dir = dir(c.chapter)
    withContext(Dispatchers.IO) { dir.mkdirs() }
    val width = pageWidth(context.resources.displayMetrics.run { maxOf(widthPixels, heightPixels) })
    for (some in (0 until count).chunked(3)) {
      if (queue.value.none { it.chapter == c.chapter }) {
        withContext(Dispatchers.IO) { dir.deleteRecursively() }
        return@coroutineScope
      }
      fetching.value = c.chapter to some.first().toFloat() / count
      told(c, some.first(), count)
      some.map { n ->
        async {
          val to = File(dir, "$n")
          // What a stopped run left is whole: pages are written beside and moved.
          if (!to.exists()) net.save("/api/chapters/${c.chapter}/pages/$n?w=$width", to)
        }
      }.awaitAll()
    }
    withContext(Dispatchers.IO) {
      val done = c.copy(pages = count, bytes = dir.listFiles().orEmpty().sumOf { it.length() })
      File(dir, "chapter.json").writeWhole(json.encodeToString(done))
      here.update { it + (c.chapter to done) }
    }
  }
}

/** The width to ask pages in, in steps of 200, so that the server and the phone keep fewer sizes. */
fun pageWidth(px: Int) = ((px + 199) / 200 * 200).coerceIn(200, 2400)

class FetchWorker(context: Context, with: WorkerParameters) : CoroutineWorker(context, with) {
  override suspend fun getForegroundInfo() = notice(null, 0, 0)

  private fun notice(c: HeldChapter?, done: Int, of: Int): ForegroundInfo {
    val n = NotificationCompat.Builder(applicationContext, App.FETCHING)
      .setSmallIcon(R.drawable.notice)
      .setContentTitle(c?.title ?: "Getting chapters")
      .setContentText(c?.name)
      .setProgress(of, done, of == 0)
      .setOngoing(true)
      .setSilent(true)
      .build()
    return ForegroundInfo(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
  }

  override suspend fun doWork(): Result {
    val app = applicationContext as App
    app.loaded.await()
    try {
      setForeground(notice(null, 0, 0))
    } catch (_: ForegroundServiceStartNotAllowedException) {
      // Started by Android with the app away: it runs as long as it is let.
    } catch (_: IllegalStateException) {
      // The same, in WorkManager's words.
    }
    return try {
      app.offline.fetchAll { c, done, of ->
        if (app.mayNotify()) app.getSystemService(NotificationManager::class.java).notify(1, notice(c, done, of).notification)
      }
      Result.success()
    } catch (_: IOException) {
      Result.retry()
    } catch (_: SignedOut) {
      Result.failure()
    }
  }
}
