// JSON shapes of the extension API's objects, as tankobon-bridge's types.rs reads them.
package tankobon.bridge

import eu.kanade.tachiyomi.source.model.Filter
import eu.kanade.tachiyomi.source.model.FilterList
import eu.kanade.tachiyomi.source.model.MangasPage
import eu.kanade.tachiyomi.source.model.Page
import eu.kanade.tachiyomi.source.model.SChapter
import eu.kanade.tachiyomi.source.model.SManga
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put

object Wire {
    val json = Json { ignoreUnknownKeys = true }

    fun JsonObject.str(key: String): String? = (this[key] as? JsonPrimitive)?.contentOrNull

    fun manga(m: SManga): JsonObject =
        buildJsonObject {
            put("url", m.url)
            put("title", m.title)
            put("artist", m.artist)
            put("author", m.author)
            put("description", m.description)
            put("genre", m.genre)
            put("status", m.status)
            put("thumbnail_url", m.thumbnail_url)
            put("initialized", m.initialized)
            memo(m.memo)?.let { put("memo", it) }
        }

    fun manga(o: JsonObject): SManga =
        SManga.create().apply {
            url = o.str("url") ?: error("manga.url is required")
            title = o.str("title") ?: ""
            artist = o.str("artist")
            author = o.str("author")
            description = o.str("description")
            genre = o.str("genre")
            status = (o["status"] as? JsonPrimitive)?.int ?: 0
            thumbnail_url = o.str("thumbnail_url")
            initialized = (o["initialized"] as? JsonPrimitive)?.boolean ?: false
            (o["memo"] as? JsonObject)?.let { memo = it }
        }

    fun page(p: MangasPage): JsonObject =
        buildJsonObject {
            put("mangas", JsonArray(p.mangas.map(::manga)))
            put("has_next_page", p.hasNextPage)
        }

    fun chapter(c: SChapter): JsonObject =
        buildJsonObject {
            put("url", c.url)
            put("name", c.name)
            put("date_upload", c.date_upload)
            put("chapter_number", c.chapter_number.toDouble())
            put("scanlator", c.scanlator)
            memo(c.memo)?.let { put("memo", it) }
        }

    fun chapter(o: JsonObject): SChapter =
        SChapter.create().apply {
            url = o.str("url") ?: error("chapter.url is required")
            name = o.str("name") ?: ""
            date_upload = (o["date_upload"] as? JsonPrimitive)?.long ?: 0
            chapter_number = (o["chapter_number"] as? JsonPrimitive)?.contentOrNull?.toFloatOrNull() ?: -1f
            scanlator = o.str("scanlator")
            (o["memo"] as? JsonObject)?.let { memo = it }
        }

    fun pageOf(p: Page): JsonObject =
        buildJsonObject {
            put("index", p.index)
            put("url", p.url)
            put("image_url", p.imageUrl)
        }

    fun pageOf(o: JsonObject): Page =
        Page((o["index"] as? JsonPrimitive)?.int ?: 0, o.str("url") ?: "", o.str("image_url"))

    private fun memo(m: JsonObject?): JsonObject? = m?.takeIf { it.isNotEmpty() }

    // Filters ---------------------------------------------------------------------------------------------------
    // Out: the list as the source builds it, each with its type, name, state and choices. In: the same list's
    // states, by position ({"index": 2, "state": 1}, groups nesting their children's), applied to a fresh list.

    fun filters(list: FilterList): JsonArray = JsonArray(list.map(::filter))

    private fun filter(f: Filter<*>): JsonObject =
        buildJsonObject {
            put("name", f.name)
            when (f) {
                is Filter.Header -> put("type", "header")
                is Filter.Separator -> put("type", "separator")
                is Filter.Select<*> -> {
                    put("type", "select")
                    put("state", f.state)
                    put("values", JsonArray(f.displayValues.map(::JsonPrimitive)))
                }
                is Filter.Text -> {
                    put("type", "text")
                    put("state", f.state)
                }
                is Filter.CheckBox -> {
                    put("type", "checkbox")
                    put("state", f.state)
                }
                is Filter.TriState -> {
                    put("type", "tristate")
                    put("state", f.state)
                }
                is Filter.Group<*> -> {
                    put("type", "group")
                    put("state", JsonArray(f.state.filterIsInstance<Filter<*>>().map(::filter)))
                }
                is Filter.Sort -> {
                    put("type", "sort")
                    put("values", JsonArray(f.values.map(::JsonPrimitive)))
                    put(
                        "state",
                        f.state?.let {
                            buildJsonObject {
                                put("index", it.index)
                                put("ascending", it.ascending)
                            }
                        } ?: JsonNull,
                    )
                }
                else -> put("type", "unknown")
            }
        }

    fun applyFilters(
        list: FilterList,
        changes: JsonArray?,
    ): FilterList {
        changes?.forEach { apply(list, it.jsonObject) }
        return list
    }

    @Suppress("UNCHECKED_CAST")
    private fun apply(
        list: List<Any?>,
        change: JsonObject,
    ) {
        val i = (change["index"] as? JsonPrimitive)?.int ?: return
        val f = list.getOrNull(i) as? Filter<*> ?: return
        val s: JsonElement = change["state"] ?: return
        when (f) {
            is Filter.Select<*> -> f.state = s.jsonPrimitive.int.coerceIn(0, (f.values.size - 1).coerceAtLeast(0))
            is Filter.Text -> f.state = s.jsonPrimitive.content
            is Filter.CheckBox -> f.state = s.jsonPrimitive.boolean
            is Filter.TriState -> f.state = s.jsonPrimitive.int.coerceIn(0, 2)
            is Filter.Group<*> -> s.jsonArray.forEach { apply(f.state, it.jsonObject) }
            is Filter.Sort ->
                f.state =
                    (s as? JsonObject)?.let {
                        Filter.Sort.Selection(it["index"]!!.jsonPrimitive.int, it["ascending"]!!.jsonPrimitive.boolean)
                    }
            else -> {}
        }
    }

    fun strings(xs: List<String>): JsonArray = buildJsonArray { xs.forEach { add(JsonPrimitive(it)) } }
}
