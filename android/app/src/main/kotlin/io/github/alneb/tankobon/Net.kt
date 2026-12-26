package io.github.alneb.tankobon

import android.content.Context
import android.webkit.CookieManager
import android.webkit.WebSettings
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import okhttp3.Call
import okhttp3.Callback
import okhttp3.Cookie
import okhttp3.CookieJar
import okhttp3.Credentials
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response

/** The server said no, in words for the person. */
class Refused(message: String, val code: Int) : Exception(message)

/** Whatever stands in front of the server wants the person to sign in (again). */
class SignedOut : Exception("Sign in to reach your server.")

/** What went wrong, for the person. */
fun Throwable.said(): String = when (this) {
  is Refused, is SignedOut -> message.orEmpty()
  is IOException -> "Your server can’t be reached."
  is IllegalArgumentException -> "Your server answered something this app doesn’t understand. Is one of them older?"
  else -> message ?: "Something went wrong."
}

/** The cookies of the sign-in page, which this app's browser keeps. */
private class BrowserCookies : CookieJar {
  private val kept get() = CookieManager.getInstance()

  override fun loadForRequest(url: HttpUrl): List<Cookie> =
    kept.getCookie(url.toString()).orEmpty().split(';').mapNotNull { Cookie.parse(url, it.trim()) }

  override fun saveFromResponse(url: HttpUrl, cookies: List<Cookie>) = cookies.forEach { kept.setCookie(url.toString(), it.toString()) }
}

/** The server, as this phone reaches it. */
class Net(private val context: Context, private val prefs: Prefs) {
  private val answers = File(context.filesDir, "answers")

  /** Whether what is shown is what was kept, because the server did not answer. */
  val offline = MutableStateFlow(false)

  /** Whether the person has to sign in again. */
  val signedOut = MutableStateFlow(false)

  val client: OkHttpClient by lazy {
    // The sign-in page may tie the session to the browser that made it.
    val agent = WebSettings.getDefaultUserAgent(context)
    OkHttpClient.Builder()
      .cookieJar(BrowserCookies())
      .followRedirects(false)
      .connectTimeout(10, TimeUnit.SECONDS)
      // A source can take its time.
      .readTimeout(90, TimeUnit.SECONDS)
      .addInterceptor { chain ->
        val r = chain.request()
        // The token and the like are for the server alone.
        val ours = r.url.host == prefs.server?.toHttpUrlOrNull()?.host
        val new = r.newBuilder().header("User-Agent", agent)
        if (ours) prefs.token?.let { new.header("Authorization", Credentials.basic("token", it)) }
        if ("/pages/" in r.url.encodedPath) new.header("Accept", "image/jxl,image/avif,image/webp,image/png,image/jpeg,image/gif")
        chain.proceed(new.build())
      }
      .build()
  }

  fun url(path: String) = prefs.server.orEmpty() + path

  /** An answer's text. */
  private suspend fun ask(path: String, method: String = "GET", body: RequestBody? = null): String {
    val r = try {
      client.newCall(Request.Builder().url(url(path)).method(method, body).build()).answer()
    } catch (e: IOException) {
      offline.value = true
      throw e
    }
    offline.value = false
    val (code, type, text) = r
    if (code == 401 || code in 300..399 || (code == 200 && "json" !in type)) {
      signedOut.value = true
      throw SignedOut()
    }
    if (code >= 400) {
      // A gateway without the server behind it.
      if (code in 502..504 && "json" !in type) throw IOException("HTTP $code")
      val why = runCatching { ((json.parseToJsonElement(text) as JsonObject)["error"] as JsonPrimitive).content }.getOrNull()
      throw Refused(why ?: "Your server answered HTTP $code.", code)
    }
    signedOut.value = false
    return text
  }

  suspend fun text(path: String): String = ask(path)

  suspend inline fun <reified T> get(path: String): T = json.decodeFromString(text(path))

  /** As [get], and kept: when the server does not answer, the last one is given instead. */
  suspend inline fun <reified T> getKept(path: String): T = json.decodeFromString(textKept(path))

  suspend fun textKept(path: String): String = try {
    ask(path).also { keep(path, it) }
  } catch (e: IOException) {
    keptText(path) ?: throw e
  }

  suspend inline fun <reified T> kept(path: String): T? = keptText(path)?.let { runCatching { json.decodeFromString<T>(it) }.getOrNull() }

  private fun file(path: String) =
    File(answers, MessageDigest.getInstance("SHA-256").digest(path.toByteArray()).joinToString("") { "%02x".format(it) }.take(32))

  suspend fun keptText(path: String): String? = withContext(Dispatchers.IO) { file(path).takeIf { it.exists() }?.readText() }

  private suspend fun keep(path: String, text: String) = withContext(Dispatchers.IO) {
    answers.mkdirs()
    file(path).writeWhole(text)
    // Series come and go; the ones looked at last are enough.
    val all = answers.listFiles().orEmpty()
    if (all.size > 400) all.sortedBy { it.lastModified() }.take(100).forEach { it.delete() }
  }

  /** Who this person is to `server`, or nothing when something in front of it wants them to sign in first. */
  suspend fun probe(server: String, token: String?): Me? {
    val ask = Request.Builder().url("$server/api/me")
    token?.let { ask.header("Authorization", Credentials.basic("token", it)) }
    val r = client.newCall(ask.build()).answer()
    if (r.code != 200 || "json" !in r.type) return null
    return runCatching { json.decodeFromString<Me>(r.text) }.getOrNull()
  }

  /** Forgets everything of this server. */
  suspend fun forget() {
    withContext(Dispatchers.IO) { answers.deleteRecursively() }
    CookieManager.getInstance().removeAllCookies(null)
    signedOut.value = false
    offline.value = false
  }

  suspend fun send(path: String, method: String, body: JsonElement? = null): String {
    val b = body?.toString()?.toRequestBody(JSON) ?: if (method == "DELETE") null else ByteArray(0).toRequestBody()
    return ask(path, method, b)
  }

  suspend fun post(path: String, body: JsonObjectBuilder.() -> Unit = {}) = send(path, "POST", buildJsonObject(body))
  suspend fun put(path: String, body: JsonObjectBuilder.() -> Unit) = send(path, "PUT", buildJsonObject(body))
  suspend fun delete(path: String, body: (JsonObjectBuilder.() -> Unit)? = null) = send(path, "DELETE", body?.let { buildJsonObject(it) })

  /** A page's bytes into `to`. */
  suspend fun save(path: String, to: File) = withContext(Dispatchers.IO) {
    client.newCall(Request.Builder().url(url(path)).build()).execute().use { r ->
      if (r.code == 401 || r.code in 300..399) throw SignedOut()
      if (!r.isSuccessful) throw Refused("The page did not come (HTTP ${r.code}).", r.code)
      val part = File(to.path + ".part")
      val body = r.body ?: throw IOException("an empty answer")
      part.outputStream().use { out -> body.byteStream().copyTo(out) }
      if (!part.renameTo(to)) throw IOException("could not be written")
    }
  }
}

private val JSON = "application/json".toMediaType()

private data class Answer(val code: Int, val type: String, val text: String)

private suspend fun Call.answer(): Answer = suspendCancellableCoroutine { go ->
  go.invokeOnCancellation { cancel() }
  enqueue(object : Callback {
    override fun onFailure(call: Call, e: IOException) = go.resumeWithException(e)

    override fun onResponse(call: Call, response: Response) {
      val a = try {
        // 204 has nothing in it and no type.
        response.use { Answer(it.code, if (it.code == 204) "json" else it.header("Content-Type").orEmpty(), it.body?.string().orEmpty()) }
      } catch (e: IOException) {
        return go.resumeWithException(e)
      }
      go.resume(a)
    }
  })
}

/** Written beside and moved, so that a phone that dies half way leaves the old one. */
fun File.writeWhole(text: String) {
  val new = File("$path.new")
  new.writeText(text)
  if (!new.renameTo(this)) throw IOException("$name could not be written")
}

/** `null` is a value here: it says "forget it". */
fun JsonObjectBuilder.putOrNull(key: String, value: JsonElement?) {
  put(key, value ?: JsonNull)
}

/** The server's address from what the person typed: https unless they say otherwise, nothing after the host but a path. */
fun serverAt(typed: String): String? {
  val text = typed.trim().trimEnd('/')
  if (text.isEmpty()) return null
  val url = (if ("://" in text) text else "https://$text").toHttpUrlOrNull() ?: return null
  return url.newBuilder().query(null).fragment(null).build().toString().trimEnd('/')
}
