package io.github.alneb.tankobon

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.io.File
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.put

/** Where the person is in a chapter, as this phone knows it. `at` in seconds. */
@Serializable
data class Place(
  val series: Long,
  val page: Int,
  val read: Boolean = false,
  val seconds: Int = 0,
  val at: Long = 0,
  val incognito: Boolean = false,
)

/** A chapter as this phone knows it: a place not sent yet counts more than what the server last said. */
fun Chapter.at(place: Place?): Chapter = when {
  place == null -> this
  place.read -> copy(read = true, lastPage = 0)
  else -> copy(lastPage = place.page)
}

/** What becomes of an older place with a newer one on top: a chapter once read stays so, and reading time adds up. */
fun Place?.then(new: Place): Place = new.copy(read = new.read || this?.read == true, seconds = new.seconds + (this?.seconds ?: 0))

/** What to send of a place kept while the server was away: nothing when the chapter was read on something else since,
 *  unless it was finished here. */
fun Place.stillCounts(server: Chapter?): Boolean = server == null || read || (server.lastReadAt ?: 0L) <= at

/** The places not on the server: those waiting for it, and all of a guest's, which stay here. */
class Reading(private val context: Context, private val net: Net, private val prefs: Prefs) {
  private val file = File(context.filesDir, "reading.json")
  private val sending = Mutex()

  val places = MutableStateFlow(
    try {
      json.decodeFromString<Map<Long, Place>>(file.readText())
    } catch (_: IOException) {
      emptyMap()
    } catch (_: IllegalArgumentException) {
      emptyMap()
    },
  )

  private suspend fun change(how: (Map<Long, Place>) -> Map<Long, Place>) = withContext(Dispatchers.IO) {
    synchronized(this@Reading) {
      places.value = how(places.value)
      file.writeWhole(json.encodeToString(places.value))
    }
  }

  /** Kept first, then sent: closing the app or a tunnel loses nothing. */
  suspend fun save(chapter: Long, place: Place) {
    change { it + (chapter to it[chapter].then(place)) }
    if (!prefs.guest) send()
  }

  /** Sends what waits. What does not arrive goes when there is a connection again. */
  suspend fun send() {
    if (prefs.guest || prefs.server == null) return
    sending.withLock {
      for ((chapter, place) in places.value) {
        try {
          if (now() - place.at > OLD_S) {
            val server = net.get<SeriesPage>("/api/series/${place.series}").chapters.find { it.id == chapter }
            if (!place.stillCounts(server)) {
              done(chapter, place)
              continue
            }
          }
          net.put("/api/chapters/$chapter/progress") {
            put("page", place.page)
            put("finished", place.read)
            put("seconds", place.seconds.coerceAtMost(600))
            put("incognito", place.incognito)
          }
          done(chapter, place)
        } catch (e: Refused) {
          // The chapter is gone; anything else may pass.
          if (e.code in setOf(400, 404, 422)) done(chapter, place)
        } catch (_: IOException) {
          return later()
        } catch (_: SignedOut) {
          return
        }
      }
    }
  }

  /** Unless more was read while it was on its way. */
  private suspend fun done(chapter: Long, sent: Place) = change { all ->
    val now = all[chapter]
    when (now) {
      null -> all
      sent -> all - chapter
      else -> all + (chapter to now.copy(seconds = (now.seconds - sent.seconds).coerceAtLeast(0)))
    }
  }

  /** What the person marks by hand replaces a place, which would undo it. */
  suspend fun drop(chapters: Collection<Long>) = change { it - chapters.toSet() }

  suspend fun mark(series: Long, chapters: Collection<Long>, read: Boolean) = change { all ->
    if (read) all + chapters.associateWith { Place(series, 0, true, at = now()) } else all - chapters.toSet()
  }

  suspend fun forget() = change { emptyMap() }

  private fun later() {
    val work = OneTimeWorkRequestBuilder<SendWorker>()
      .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
      .build()
    WorkManager.getInstance(context).enqueueUniqueWork("reading", ExistingWorkPolicy.KEEP, work)
  }

  private companion object {
    /** Older than this, something else may have read on since. */
    const val OLD_S = 600
  }
}

fun now() = System.currentTimeMillis() / 1000

class SendWorker(context: Context, with: WorkerParameters) : CoroutineWorker(context, with) {
  override suspend fun doWork(): Result {
    val app = applicationContext as App
    app.reading.send()
    app.loaded.await()
    app.notes.sync()
    return if (app.reading.places.value.isEmpty() || app.prefs.guest || app.net.signedOut.value) Result.success() else Result.retry()
  }
}
