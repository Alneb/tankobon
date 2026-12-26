package io.github.alneb.tankobon

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageInstaller.SessionParams
import androidx.core.app.PendingIntentCompat
import androidx.core.content.IntentCompat
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response

private const val RELEASES = "https://github.com/Alneb/tankobon/releases"

/** The build in the address of a release: `…/releases/tag/android-12` is 12. */
fun buildAt(address: String): Int? = address.substringAfter("/releases/tag/android-", "").toIntOrNull()

/** The checksum of `file` in a list as `sha256sum` writes it. */
fun sumOf(sums: String, file: String): String? = sums.lines().firstOrNull { it.substringAfter("  ", "") == file }?.substringBefore("  ")

/** Newer builds of this app, from its releases: looked for once a day, installed when the person says so. Android lets
 *  in only a build signed with the same key. */
class AppUpdate(private val context: Context) {
  /** The newer build, if there is one. */
  val newer = MutableStateFlow<Int?>(null)

  /** How much of it is here, in percent, while it is on its way. */
  val percent = MutableStateFlow<Int?>(null)

  private val pace = Pace(TimeUnit.DAYS.toMillis(1))
  private val file = "tankobon.apk"

  // Not the server's client: nothing of the server goes to GitHub.
  private val client by lazy { OkHttpClient.Builder().readTimeout(30, TimeUnit.SECONDS).build() }

  private fun <T> ask(url: String, follow: Boolean = true, read: (Response) -> T): T {
    val c = if (follow) client else client.newBuilder().followRedirects(false).build()
    return c.newCall(Request.Builder().url(url).header("User-Agent", "tankobon").build()).execute().use(read)
  }

  suspend fun look(asked: Boolean = false) {
    if (BuildConfig.DEBUG || (!pace.may(System.currentTimeMillis()) && !asked)) return
    try {
      val build = withContext(Dispatchers.IO) { ask("$RELEASES/latest", follow = false) { buildAt(it.header("Location").orEmpty()) } }
      newer.value = build?.takeIf { it > BuildConfig.VERSION_CODE }
    } catch (_: IOException) {
      // Tomorrow, then.
    }
  }

  /** Gets it and hands it to Android, which asks the person; otherwise why not. */
  suspend fun install(build: Int): String? {
    if (!percent.compareAndSet(null, 0)) return null
    return try {
      withContext(Dispatchers.IO) {
        val release = "$RELEASES/download/android-$build"
        val sum = ask("$release/SHA256SUMS") { if (it.isSuccessful) sumOf(it.body?.string().orEmpty(), file) else null }
          ?: throw IOException("the release has no $file")
        ask("$release/$file") { if (it.isSuccessful) hand(it, sum) else throw IOException("GitHub answered ${it.code}") }
      }
      null
    } catch (e: IOException) {
      "The update couldn’t be downloaded: ${e.message ?: "the connection broke"}"
    } catch (_: SecurityException) {
      "This device doesn’t let tankobon install its update."
    } finally {
      percent.value = null
    }
  }

  private fun hand(from: Response, sum: String) {
    val installer = context.packageManager.packageInstaller
    val id = installer.createSession(SessionParams(SessionParams.MODE_FULL_INSTALL).apply { setAppPackageName(context.packageName) })
    var given = false
    try {
      installer.openSession(id).use { session ->
        if (written(from, session) != sum) throw IOException("what arrived isn’t what was published")
        val tell = PendingIntentCompat.getBroadcast(context, id, Intent(context, Installed::class.java), PendingIntent.FLAG_UPDATE_CURRENT, true)
        session.commit(checkNotNull(tell).intentSender)
        given = true
      }
    } finally {
      if (!given) installer.abandonSession(id)
    }
  }

  /** Puts it all into `session`: the checksum of what arrived. */
  private fun written(from: Response, session: PackageInstaller.Session): String {
    val body = from.body ?: throw IOException("an empty answer")
    val all = body.contentLength()
    val digest = MessageDigest.getInstance("SHA-256")
    session.openWrite(file, 0, all).use { out ->
      val part = ByteArray(64 * 1024)
      var done = 0L
      body.byteStream().use { input ->
        while (true) {
          val n = input.read(part)
          if (n < 0) break
          digest.update(part, 0, n)
          out.write(part, 0, n)
          done += n
          if (all > 0) percent.value = (done * 100 / all).toInt()
        }
      }
      session.fsync(out)
    }
    return digest.digest().joinToString("") { "%02x".format(it) }
  }
}

/** What Android says of the installation: first that it wants to ask the person, then how it went. */
class Installed : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
      PackageInstaller.STATUS_PENDING_USER_ACTION ->
        IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java)
          ?.let { context.startActivity(it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
      // Installed, or the person said no.
      PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> Unit
      else -> {
        val why = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE) ?: "Android gave no reason"
        (context.applicationContext as App).said.value = "The update wasn’t installed: $why"
      }
    }
  }
}
