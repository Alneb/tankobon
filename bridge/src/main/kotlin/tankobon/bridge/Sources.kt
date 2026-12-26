// Loaded extensions. A jar is loaded only when one of its sources is used, and the least recently used are let go
// past a few, so a long session does not keep every extension's classes (Suwayomi keeps them all).
package tankobon.bridge

import eu.kanade.tachiyomi.source.CatalogueSource
import eu.kanade.tachiyomi.source.Source
import eu.kanade.tachiyomi.source.SourceFactory
import java.io.File
import java.net.URLClassLoader

object Sources {
    private const val MAX_JARS = 8

    private class Loaded(
        val loader: URLClassLoader,
        val sources: List<CatalogueSource>,
    )

    // Access order: the eldest is the least recently used.
    private val jars = LinkedHashMap<String, Loaded>(16, 0.75f, true)

    @Synchronized
    fun load(
        jar: String,
        cls: String,
    ): List<CatalogueSource> {
        jars[jar]?.let { return it.sources }
        val file = File(Runtime.extensions, File(jar).name)
        if (!file.isFile) throw Extensions.Fail("extension not installed: $jar")
        // Parent first (the default): the extension API and libraries come from the sidecar, never the extension.
        val loader = URLClassLoader(arrayOf(file.toURI().toURL()), javaClass.classLoader)
        val sources =
            try {
                when (val o = Class.forName(cls, false, loader).getDeclaredConstructor().newInstance()) {
                    is SourceFactory -> o.createSources()
                    is Source -> listOf(o)
                    else -> throw Extensions.Fail("$cls is not a source")
                }.filterIsInstance<CatalogueSource>()
            } catch (e: Throwable) {
                loader.close()
                throw e
            }
        jars[jar] = Loaded(loader, sources)
        while (jars.size > MAX_JARS) {
            val eldest = jars.entries.first()
            jars.remove(eldest.key)
            eldest.value.loader.close()
        }
        return sources
    }

    fun get(
        jar: String,
        cls: String,
        id: Long,
    ): CatalogueSource = load(jar, cls).firstOrNull { it.id == id } ?: throw Extensions.Fail("source $id is not in $jar")

    @Synchronized
    fun unloadJar(jar: String) {
        jars.remove(jar)?.loader?.close()
    }

    @Synchronized
    fun loadedJars(): List<String> = jars.keys.toList()

    @Synchronized
    fun clear() {
        jars.values.forEach { it.loader.close() }
        jars.clear()
    }
}
