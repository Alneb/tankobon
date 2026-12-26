// Turns what an extension throws into a reply the server can show: a kind it can act on, and a short message.
package tankobon.bridge

import eu.kanade.tachiyomi.network.HttpException
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.io.IOException
import java.net.SocketTimeoutException
import java.net.UnknownHostException

object Errors {
    fun reply(
        id: Long,
        e: Throwable,
    ): JsonObject {
        val (kind, message) = classify(e)
        if (kind == "extension" || kind == "internal") e.printStackTrace()
        return buildJsonObject {
            put("id", id)
            put(
                "error",
                buildJsonObject {
                    put("kind", kind)
                    put("message", message)
                },
            )
        }
    }

    private fun classify(e: Throwable): Pair<String, String> {
        val msg = e.message?.take(500)
        return when {
            e is Extensions.Fail -> "extension" to (msg ?: "extension error")
            e is HttpException -> "http" to "HTTP ${e.code}"
            e is UnknownHostException -> "network" to "cannot reach ${msg ?: "the site"}"
            e is SocketTimeoutException -> "network" to "the site did not answer in time"
            msg?.contains("Cloudflare", ignoreCase = true) == true -> "cloudflare" to msg
            e is IOException -> "network" to (msg ?: "network error")
            e is NoClassDefFoundError && msg?.contains("cef", ignoreCase = true) == true ->
                "webview" to "this extension needs a web browser, which tankobon does not run"
            e is LinkageError -> "extension" to "the extension does not fit this app: ${e.javaClass.simpleName}: $msg"
            e is UnsupportedOperationException -> "unsupported" to (msg ?: "the source does not do that")
            e is IllegalStateException || e is IllegalArgumentException -> "extension" to (msg ?: e.javaClass.simpleName)
            else -> "internal" to "${e.javaClass.simpleName}: ${msg ?: ""}"
        }
    }
}
