package io.github.alneb.tankobon

import android.net.ConnectivityManager
import android.os.SystemClock
import coil3.SingletonImageLoader
import coil3.decode.BlackholeDecoder
import coil3.request.CachePolicy
import coil3.request.ImageRequest
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap

/** Does `what` where it is no matter if it fails: it was only ahead of time. */
suspend fun quietly(what: suspend () -> Unit) {
  try {
    what()
  } catch (_: IOException) {
  } catch (_: Refused) {
  } catch (_: SignedOut) {
  } catch (_: IllegalArgumentException) {
  }
}

/** What is fetched before the person gets to it. Pages go to the cache on the disk as they come, not decoded. */
class Ahead(private val app: App) {
  private class Count(val pages: Int, val at: Long)

  private val counts = ConcurrentHashMap<Long, Count>()

  /** How many pages a chapter has. A source is slow to say, so what it said is good for a while. */
  suspend fun count(chapter: Long): Int {
    app.loaded.await()
    app.offline.here.value[chapter]?.let { return it.pages }
    counts[chapter]?.takeIf { SystemClock.elapsedRealtime() - it.at < GOOD_MS }?.let { return it.pages }
    val n = app.net.getKept<Pages>("/api/chapters/$chapter/pages").count
    if (n > 0) counts[chapter] = Count(n, SystemClock.elapsedRealtime())
    return n
  }

  fun url(chapter: Long, n: Int, width: Int, crop: Boolean) =
    app.net.url("/api/chapters/$chapter/pages/$n?w=${pageWidth(width)}${if (crop) "&crop=1" else ""}")

  suspend fun page(url: String) {
    val ask = ImageRequest.Builder(app).data(url).memoryCachePolicy(CachePolicy.DISABLED).decoderFactory(BlackholeDecoder.Factory()).build()
    SingletonImageLoader.get(app).execute(ask)
  }

  /** The chapter the person will probably open: its first pages from where they are. */
  suspend fun warm(chapter: Chapter) = quietly {
    val count = count(chapter.id)
    if (chapter.id in app.offline.here.value) return@quietly
    val from = if (chapter.read) 0 else chapter.lastPage.coerceIn(0, (count - 1).coerceAtLeast(0))
    val width = app.resources.displayMetrics.widthPixels
    for (n in from until minOf(from + 3, count)) page(url(chapter.id, n, width, app.prefs.reader.crop))
  }

  /** How many pages ahead: a few where each costs, else some chapters' worth. */
  fun far(): Int = if (app.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered) 8 else 40

  fun forget() = counts.clear()

  private companion object {
    const val GOOD_MS = 15 * 60_000L
  }
}
