// tankobon: the vendored NetworkHelper drops loaded sources when the user agent changes; ours live in
// tankobon.bridge.Sources.
package suwayomi.tachidesk.manga.impl.util.source

object GetSource {
    fun unregisterAllSources() = tankobon.bridge.Sources.clear()
}
