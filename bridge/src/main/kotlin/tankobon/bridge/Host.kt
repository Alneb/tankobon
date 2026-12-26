// Calls from the sidecar to the server (docs/BRIDGE.md, "Calls from the sidecar"). Only `js.*` for now: the
// server runs extensions' JavaScript in QuickJS, so the sidecar carries no JavaScript engine of its own.
package tankobon.bridge

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong

object Host {
    class Failed(
        message: String,
    ) : RuntimeException(message)

    private val next = AtomicLong(1)
    private val waiting = ConcurrentHashMap<Long, CompletableFuture<JsonObject>>()

    @Volatile
    lateinit var send: (JsonObject) -> Unit

    /** Blocks until the server answers (the APIs that need this, such as QuickJs, are synchronous). */
    @JvmStatic
    fun call(
        method: String,
        params: JsonObject,
    ): JsonElement {
        val n = next.getAndIncrement()
        val answer = CompletableFuture<JsonObject>()
        waiting[n] = answer
        try {
            send(
                buildJsonObject {
                    put("call", n)
                    put("method", method)
                    put("params", params)
                },
            )
            val a = answer.get(60, TimeUnit.SECONDS)
            a["error"]?.let { e ->
                if (e !is JsonNull) throw Failed(e.jsonObject["message"]?.jsonPrimitive?.content ?: "the server refused")
            }
            return a["result"] ?: JsonNull
        } finally {
            waiting.remove(n)
        }
    }

    /** An `{"answer": n, …}` line from the server. */
    fun answered(line: JsonObject) {
        val n = line["answer"]?.jsonPrimitive?.long ?: return
        waiting.remove(n)?.complete(line)
    }
}
