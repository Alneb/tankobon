package io.github.alneb.tankobon

import android.Manifest
import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.view.InputDevice
import androidx.core.app.NotificationCompat
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.disk.DiskCache
import coil3.disk.directory
import coil3.network.okhttp.OkHttpNetworkFetcherFactory
import coil3.request.crossfade
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch

/** The app: one of each thing, for its screens and its workers. */
class App : Application(), SingletonImageLoader.Factory {
  val prefs by lazy { Prefs(this) }
  val net by lazy { Net(this, prefs) }
  val reading by lazy { Reading(this, net, prefs) }
  val offline by lazy { Offline(this, net, prefs) }
  val notes by lazy { Notes(this, net, prefs) }
  val ahead by lazy { Ahead(this) }
  val updates by lazy { AppUpdate(this) }

  /** Work that outlives a screen: the last place read, a chapter wanted. */
  val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

  /** Something short for the person. */
  val said = MutableStateFlow<String?>(null)

  /** Goes up when something changed that screens show. */
  val changes = MutableStateFlow(0)

  /** The chapters kept here and the notes are known. */
  val loaded = CompletableDeferred<Unit>()

  override fun onCreate() {
    super.onCreate()
    // Read before the first screen: it says whether this is an e-ink one.
    prefs.eink
    // The ROM's screen service is looked for in the background: known by the first page.
    if (Eink.on) org.openink.screen.EinkScreen.get(this)
    val notices = getSystemService(NotificationManager::class.java)
    notices.createNotificationChannel(NotificationChannel(NEW, "New chapters", NotificationManager.IMPORTANCE_DEFAULT))
    notices.createNotificationChannel(NotificationChannel(FETCHING, "Chapters coming to this device", NotificationManager.IMPORTANCE_LOW))
    scope.launch {
      notes.load()
      offline.load()
      loaded.complete(Unit)
    }
    lookForChapters()
  }

  fun mayNotify() = android.os.Build.VERSION.SDK_INT < 33 ||
    checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

  private var syncs: Job? = null

  /** Notes go to the server once the pen rests, not at each stroke. */
  fun notesSoon() {
    syncs?.cancel()
    syncs = scope.launch {
      delay(4_000)
      // Not stopped half-way by the next stroke.
      scope.launch { notes.sync() }
    }
  }

  /** What this person may do can change after they came in. */
  suspend fun askAccess() = quietly {
    if (prefs.server != null) net.get<Me>("/api/me").access.let { if (it != prefs.access) prefs.access = it }
  }

  /** Whether something can write on the screen as a pen does. */
  val hasPen: Boolean get() = prefs.penSeen || digitizer
  private val digitizer by lazy { penAmong(InputDevice.getDeviceIds().toList().mapNotNull { InputDevice.getDevice(it)?.sources }, Eink.boox) }

  /** Every six hours, whether there are new chapters; not at all when the person does not want to know. */
  fun lookForChapters() {
    val works = WorkManager.getInstance(this)
    if (!prefs.notices || prefs.server == null) {
      works.cancelUniqueWork("new chapters")
      return
    }
    val work = PeriodicWorkRequestBuilder<NewChapters>(6, TimeUnit.HOURS)
      .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
      .build()
    works.enqueueUniquePeriodicWork("new chapters", ExistingPeriodicWorkPolicy.KEEP, work)
  }

  /** Leaves the server: everything of it goes. */
  suspend fun leave() {
    notes.sync()
    offline.dropAll()
    reading.forget()
    notes.forget()
    net.forget()
    ahead.forget()
    SingletonImageLoader.get(this).run {
      memoryCache?.clear()
      diskCache?.clear()
    }
    prefs.toldOf = 0
    prefs.token = null
    prefs.server = null
    lookForChapters()
  }

  override fun newImageLoader(context: PlatformContext) = ImageLoader.Builder(context)
    .components {
      add(OkHttpNetworkFetcherFactory(callFactory = { net.client }))
      add(JxlDecoder.Factory())
      add(AvifPages.Factory())
    }
    .diskCache { DiskCache.Builder().directory(cacheDir.resolve("pictures")).maxSizeBytes(2L shl 30).build() }
    .crossfade(!Eink.on)
    .build()

  companion object {
    const val NEW = "new"
    const val FETCHING = "fetching"
  }
}

/** Whether these input devices, by their sources, have a pen among them. Many a phone's touchscreen says it takes one that was
 *  never sold with it; a real one has a device of its own beside the one for fingers. */
fun penAmong(sources: List<Int>, boox: Boolean): Boolean {
  fun Int.has(source: Int) = this and source == source
  val pens = sources.filter { it.has(InputDevice.SOURCE_STYLUS) }
  return pens.isNotEmpty() && (boox || sources.any { it.has(InputDevice.SOURCE_TOUCHSCREEN) && !it.has(InputDevice.SOURCE_STYLUS) })
}

/** Series with chapters that came since the last time, by title. */
fun arrived(chapters: List<Event>, since: Long): Map<String, List<Event>> =
  chapters.filter { it.at > since && !it.read }.groupBy { it.series }

class NewChapters(context: Context, with: WorkerParameters) : CoroutineWorker(context, with) {
  override suspend fun doWork(): Result {
    val app = applicationContext as App
    if (app.prefs.server == null) return Result.success()
    app.reading.send()
    app.loaded.await()
    app.notes.sync()
    val all = try {
      app.net.get<Events>("/api/updates?limit=100").chapters
    } catch (_: IOException) {
      return Result.retry()
    } catch (_: SignedOut) {
      return Result.success()
    } catch (_: Refused) {
      return Result.success()
    }
    val since = app.prefs.toldOf
    all.maxOfOrNull { it.at }?.let { app.prefs.toldOf = maxOf(it, since) }
    val new = arrived(all, since)
    // The first time everything is new.
    if (since == 0L || new.isEmpty() || !app.mayNotify()) return Result.success()
    val open = PendingIntent.getActivity(
      app, 0, Intent(app, MainActivity::class.java).putExtra(MainActivity.UPDATES, true),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
    val lines = new.map { (series, some) -> if (some.size == 1) "$series: ${some[0].chapter}" else "$series: ${some.size} chapters" }
    val count = new.values.sumOf { it.size }
    val notice = NotificationCompat.Builder(app, App.NEW)
      .setSmallIcon(R.drawable.notice)
      .setContentTitle(if (count == 1) "A new chapter" else "$count new chapters")
      .setContentText(lines.joinToString(" · "))
      .setStyle(NotificationCompat.InboxStyle().also { s -> lines.take(7).forEach(s::addLine) })
      .setContentIntent(open)
      .setAutoCancel(true)
      .build()
    app.getSystemService(NotificationManager::class.java).notify(2, notice)
    return Result.success()
  }
}
