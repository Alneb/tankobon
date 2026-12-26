package io.github.alneb.tankobon

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNamingStrategy
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject

/** The server's answers (docs/API.md), as far as the app looks at them. */
val json = Json {
  ignoreUnknownKeys = true
  coerceInputValues = true
  encodeDefaults = true
  namingStrategy = JsonNamingStrategy.SnakeCase
}

@Serializable data class Me(val access: String = "full")

@Serializable data class About(val name: String = "", val version: String = "", val library: Int = 0)

/** A series as the library lists it. Source ids are text: 64-bit; "0" is the library folder. */
@Serializable
data class LibrarySeries(
  val id: Long,
  val title: String,
  val source: String = "0",
  val chapters: Int = 0,
  val unread: Int = 0,
  val new: Int = 0,
  val downloaded: Int = 0,
  val bookmarks: Int = 0,
  val started: Boolean = false,
  val status: String = "unknown",
  val categories: List<Long> = emptyList(),
  val lastReadAt: Long? = null,
  val latestAt: Long? = null,
  val addedAt: Long? = null,
  val nextChapter: Long? = null,
)

@Serializable data class Library(val series: List<LibrarySeries> = emptyList())

@Serializable data class Category(val id: Long, val name: String, val count: Int = 0, val sort: String? = null)

@Serializable data class Categories(val categories: List<Category> = emptyList())

@Serializable
data class Series(
  val id: Long,
  val title: String,
  val source: String = "0",
  val url: String = "",
  val author: String? = null,
  val artist: String? = null,
  val description: String? = null,
  val genres: List<String> = emptyList(),
  val status: String = "unknown",
  val inLibrary: Boolean = false,
  val categories: List<Long> = emptyList(),
  val autoDownload: Boolean? = null,
  val fetchInterval: Int? = null,
  val intervalSet: Boolean = false,
  val nextUpdate: Long? = null,
  val readerOptions: String? = null,
  val chapterView: String? = null,
)

@Serializable
data class Chapter(
  val id: Long,
  val name: String,
  val url: String = "",
  val number: Double? = null,
  val numberLabel: String? = null,
  val volume: Double? = null,
  val scanlator: String? = null,
  val uploadedAt: Long? = null,
  val fetchedAt: Long = 0,
  val downloaded: Boolean = false,
  val pageCount: Int? = null,
  val read: Boolean = false,
  val bookmarked: Boolean = false,
  val lastPage: Int = 0,
  val lastReadAt: Long? = null,
)

@Serializable data class SourceName(val name: String = "", val lang: String = "", val baseUrl: String? = null)

/** A series with its chapters, in reading order. */
@Serializable data class SeriesPage(val series: Series, val source: SourceName? = null, val chapters: List<Chapter> = emptyList())

@Serializable data class Pages(val series: Long, val count: Int)

@Serializable
data class Event(
  val chapterId: Long,
  val chapter: String,
  val seriesId: Long,
  val series: String,
  val at: Long,
  val numberLabel: String? = null,
  val read: Boolean = false,
  val lastPage: Int = 0,
  val pageCount: Int? = null,
  val resume: Long? = null,
)

@Serializable data class Events(val chapters: List<Event> = emptyList(), val unseen: Int = 0)

@Serializable
data class UpdateSettings(
  val intervalHours: Int = 24,
  val include: List<Long> = emptyList(),
  val exclude: List<Long> = emptyList(),
  val skipCompleted: Boolean = true,
  val skipUnread: Boolean = false,
  val skipNotStarted: Boolean = false,
  val smart: Boolean = true,
  val autoDownload: Boolean = false,
  val downloadInclude: List<Long> = emptyList(),
  val downloadExclude: List<Long> = emptyList(),
  val downloadNewOnly: Boolean = true,
  val downloadIfCaughtUp: Boolean = false,
  val downloadLimit: Int = 0,
  val downloadAhead: Int = 0,
  val deleteAfterRead: Int? = null,
  val deleteOnMarkRead: Boolean = false,
  val deleteExclude: List<Long> = emptyList(),
)

@Serializable data class UpdateRun(val total: Int = 0, val done: Int = 0, val newChapters: Int = 0, val current: List<String> = emptyList())

@Serializable data class UpdateTrouble(val seriesId: Long = 0, val title: String = "", val sourceName: String = "", val error: String = "")

@Serializable
data class UpdateReport(val finishedAt: Long = 0, val checked: Int = 0, val newChapters: Int = 0, val errors: List<UpdateTrouble> = emptyList())

@Serializable
data class UpdateStatus(
  val running: UpdateRun? = null,
  val last: UpdateReport? = null,
  val nextRun: Long? = null,
  val settings: UpdateSettings = UpdateSettings(),
)

@Serializable
data class QueueItem(
  val chapterId: Long,
  val seriesId: Long,
  val seriesTitle: String = "",
  val chapterName: String = "",
  val state: String = "queued",
  val error: String? = null,
  val done: Int? = null,
  val total: Int? = null,
)

@Serializable data class Queue(val paused: Boolean = false, val items: List<QueueItem> = emptyList())

@Serializable
data class Source(
  val id: String,
  val pkg: String = "",
  val name: String,
  val lang: String = "",
  val baseUrl: String? = null,
  val supportsLatest: Boolean = false,
  val pinned: Boolean = false,
  val lastUsedAt: Long? = null,
  val nsfw: Boolean = false,
)

@Serializable data class Sources(val bridge: Boolean = false, val sources: List<Source> = emptyList())

/** A series as a source tells of it. It goes back to the server as it came, `memo` included. */
@Serializable
data class Manga(
  val url: String,
  val title: String = "",
  val artist: String? = null,
  val author: String? = null,
  val description: String? = null,
  val genre: String? = null,
  val status: Int = 0,
  val thumbnailUrl: String? = null,
  val initialized: Boolean = false,
  val memo: JsonElement? = null,
) {
  /** With what `new` knows; what it leaves out stays. */
  fun with(new: Manga) = new.copy(
    title = new.title.ifEmpty { title },
    thumbnailUrl = new.thumbnailUrl?.ifEmpty { null } ?: thumbnailUrl,
    author = new.author ?: author,
    description = new.description ?: description,
    genre = new.genre ?: genre,
    memo = new.memo ?: memo,
  )
}

@Serializable data class MangaPage(val mangas: List<Manga> = emptyList(), val hasNextPage: Boolean = false, val library: Map<String, Long> = emptyMap())

@Serializable data class RemoteChapter(val url: String, val name: String = "", val dateUpload: Long = 0, val scanlator: String? = null)

@Serializable
data class RemoteSeries(val source: SourceName? = null, val manga: Manga, val chapters: List<RemoteChapter> = emptyList(), val library: Long? = null)

@Serializable data class Kept(val seriesId: Long)

@Serializable data class ExtensionRow(val pkg: String, val name: String = "", val versionName: String = "", val nsfw: Boolean = false)

@Serializable data class InstalledExtension(val extension: ExtensionRow, val update: JsonElement? = null) {
  val hasUpdate get() = update != null && update !is JsonNull && update.toString() != "false"
}

@Serializable
data class AvailableExtension(val pkg: String, val name: String, val versionName: String = "", val nsfw: Boolean = false, val langs: List<String> = emptyList())

@Serializable data class Repo(val url: String, val name: String? = null, val error: String? = null)

@Serializable
data class Extensions(
  val bridge: Boolean = false,
  val repos: List<Repo> = emptyList(),
  val installed: List<InstalledExtension> = emptyList(),
  val available: List<AvailableExtension> = emptyList(),
)

@Serializable
data class Share(
  val token: String,
  val seriesId: Long,
  val seriesTitle: String = "",
  val hasPassword: Boolean = false,
  val download: Boolean = true,
  val expiresAt: Long? = null,
  val visits: Int = 0,
)

@Serializable data class Shares(val shares: List<Share> = emptyList())

/** The filters whose state is not what the source gave, as the server takes them: by place, a group's own inside it. */
fun filterChanges(was: JsonArray, now: JsonArray): JsonArray = JsonArray(
  now.mapIndexedNotNull { i, f ->
    val (a, b) = (was[i] as JsonObject)["state"] to (f as JsonObject)["state"]
    if (a == b || b == null) return@mapIndexedNotNull null
    val group = (f["type"] as? kotlinx.serialization.json.JsonPrimitive)?.content == "group"
    val state = if (group) filterChanges(a as JsonArray, b as JsonArray) else b
    JsonObject(mapOf("index" to kotlinx.serialization.json.JsonPrimitive(i), "state" to state))
  },
)
