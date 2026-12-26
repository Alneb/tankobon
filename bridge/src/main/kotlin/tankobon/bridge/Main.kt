// The sidecar's entry point: JSON lines on stdin, replies on stdout (see docs/BRIDGE.md). Exits at end of input.
package tankobon.bridge

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put
import java.io.File
import java.io.FileDescriptor
import java.io.FileOutputStream
import java.io.PrintStream
import java.util.concurrent.ConcurrentHashMap
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val opts = args.toList().zipWithNext().toMap()
    val data = File(opts["--data"] ?: error("--data <dir> is required")).absoluteFile
    // stdout is the wire. Extensions print; their prints go to stderr with the logs.
    val wire = PrintStream(FileOutputStream(FileDescriptor.out), false, Charsets.UTF_8)
    System.setOut(System.err)

    Runtime.setup(data, flareSolverr = opts["--flaresolverr"])
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    val jobs = ConcurrentHashMap<Long, Job>()

    fun send(reply: JsonObject) {
        val line = reply.toString()
        synchronized(wire) {
            wire.println(line)
            wire.flush()
        }
    }
    Host.send = ::send

    System.`in`.bufferedReader(Charsets.UTF_8).forEachLine { line ->
        val req = runCatching { Wire.json.parseToJsonElement(line).jsonObject }.getOrNull() ?: return@forEachLine
        if (req.containsKey("answer")) {
            Host.answered(req)
            return@forEachLine
        }
        val id = req["id"]?.jsonPrimitive?.long ?: return@forEachLine
        val method = req["method"]?.jsonPrimitive?.content ?: return@forEachLine
        val params = req["params"] as? JsonObject ?: JsonObject(emptyMap())
        if (method == "cancel") {
            params["id"]?.jsonPrimitive?.long?.let { jobs.remove(it)?.cancel() }
            return@forEachLine
        }
        jobs[id] =
            scope.launch {
                val reply =
                    try {
                        val result: JsonElement = Rpc.handle(method, params) ?: JsonNull
                        buildJsonObject {
                            put("id", id)
                            put("result", result)
                        }
                    } catch (e: CancellationException) {
                        null
                    } catch (e: Throwable) {
                        Errors.reply(id, e)
                    }
                jobs.remove(id)
                reply?.let(::send)
            }
    }
    exitProcess(0)
}
