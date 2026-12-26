// The methods the server can call. Every source call names its extension (jar + class) and source id, so the
// sidecar keeps no registry: the server's database is the one list of what is installed.
package tankobon.bridge

import eu.kanade.tachiyomi.network.GET
import eu.kanade.tachiyomi.network.awaitSuccess
import eu.kanade.tachiyomi.source.online.HttpSource
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put
import tankobon.bridge.Wire.str
import java.io.File
import java.util.UUID

object Rpc {
    const val VERSION = 1

    suspend fun handle(
        method: String,
        p: JsonObject,
    ): JsonElement? =
        when (method) {
            "hello" ->
                buildJsonObject {
                    put("protocol", VERSION)
                    put("lib_min", Extensions.LIB_MIN)
                    put("lib_max", Extensions.LIB_MAX)
                }
            "memory" -> {
                val rt = java.lang.Runtime.getRuntime()
                buildJsonObject {
                    put("heap_used", rt.totalMemory() - rt.freeMemory())
                    put("heap_max", rt.maxMemory())
                    put("loaded_jars", Wire.strings(Sources.loadedJars()))
                }
            }
            "install" -> Extensions.install(File(p.str("file") ?: error("file is required (a .jar or .apk)")))
            "uninstall" -> {
                val jar = File(p.str("jar") ?: error("jar is required")).name
                Sources.unloadJar(jar)
                File(Runtime.extensions, jar).delete()
                null
            }
            "sources" -> {
                val (jar, cls) = ext(p)
                JsonArray(Sources.load(jar, cls).map(Extensions::sourceInfo))
            }
            "popular" -> Wire.page(source(p).getPopularManga(pageNo(p)))
            "latest" -> Wire.page(source(p).getLatestUpdates(pageNo(p)))
            "search" -> {
                val s = source(p)
                val filters = Wire.applyFilters(s.getFilterList(), p["filters"] as? JsonArray)
                Wire.page(s.getSearchManga(pageNo(p), p.str("query") ?: "", filters))
            }
            "filters" -> Wire.filters(source(p).getFilterList())
            "preferences" -> Preferences.list(source(p))
            "set_preference" -> {
                Preferences.set(source(p), p["index"]?.jsonPrimitive?.int ?: error("index is required"), p["value"] ?: error("value is required"))
                // Sources read their settings once, when they are made.
                Sources.unloadJar(ext(p).first)
                Preferences.list(source(p))
            }
            // Details and chapters in one call: lib 1.6 sources refuse two updates of one series at once.
            "update" -> {
                val m = Wire.manga(obj(p, "manga"))
                val details = (p["details"] as? JsonPrimitive)?.boolean ?: true
                val chapters = (p["chapters"] as? JsonPrimitive)?.boolean ?: true
                val up = source(p).getMangaUpdate(m, emptyList(), fetchDetails = details, fetchChapters = chapters)
                buildJsonObject {
                    put("manga", Wire.manga(up.manga.also { it.url = it.url.ifEmpty { m.url } }))
                    put("chapters", JsonArray(up.chapters.map(Wire::chapter)))
                }
            }
            "pages" -> JsonArray(source(p).getPageList(Wire.chapter(obj(p, "chapter"))).map(Wire::pageOf))
            "image" -> image(p)
            "thumbnail" -> thumbnail(p)
            // Diagnostics: runs a script through QuickJs as an extension would; the reply is the Java value.
            "js" ->
                app.cash.quickjs.QuickJs.create().use { q ->
                    val v = q.evaluate(p.str("script") ?: error("script is required"))
                    buildJsonObject {
                        put("class", v?.javaClass?.simpleName)
                        put(
                            "value",
                            when (v) {
                                is IntArray -> v.contentToString()
                                is LongArray -> v.contentToString()
                                is DoubleArray -> v.contentToString()
                                is BooleanArray -> v.contentToString()
                                is Array<*> -> v.contentToString()
                                else -> v?.toString()
                            },
                        )
                    }
                }
            else -> throw Extensions.Fail("unknown method $method")
        }

    private fun ext(p: JsonObject): Pair<String, String> {
        val e = obj(p, "ext")
        return (e.str("jar") ?: error("ext.jar is required")) to (e.str("class") ?: error("ext.class is required"))
    }

    private fun source(p: JsonObject) =
        ext(p).let { (jar, cls) -> Sources.get(jar, cls, p["source"]?.jsonPrimitive?.long ?: error("source is required")) }

    private fun pageNo(p: JsonObject) = (p["page"] as? JsonPrimitive)?.int ?: 1

    private fun obj(
        p: JsonObject,
        key: String,
    ) = p[key]?.jsonObject ?: error("$key is required")

    /** A cover: a plain GET with the source's client and headers (its page logic is for chapter pages). */
    private suspend fun thumbnail(p: JsonObject): JsonObject {
        val s = source(p) as? HttpSource ?: throw Extensions.Fail("this source serves no images")
        val url = p.str("url") ?: error("url is required")
        val res = s.client.newCall(GET(url, s.headers)).awaitSuccess()
        return save(res)
    }

    private fun save(res: okhttp3.Response): JsonObject {
        val tmp = File(Runtime.data, "tmp").apply { mkdirs() }
        val out = File(tmp, UUID.randomUUID().toString())
        res.use {
            val body = it.body
            out.outputStream().use { o -> body.byteStream().copyTo(o) }
            return buildJsonObject {
                put("path", out.absolutePath)
                put("mime", body.contentType()?.let { t -> "${t.type}/${t.subtype}" })
                put("size", out.length())
            }
        }
    }

    /** Fetches one page image through the source's own client into a temp file the server streams and deletes. */
    private suspend fun image(p: JsonObject): JsonObject {
        val s = source(p) as? HttpSource ?: throw Extensions.Fail("this source serves no images")
        val page = Wire.pageOf(obj(p, "page"))
        if (page.imageUrl.isNullOrEmpty()) page.imageUrl = s.getImageUrl(page)
        return save(s.getImage(page))
    }
}
