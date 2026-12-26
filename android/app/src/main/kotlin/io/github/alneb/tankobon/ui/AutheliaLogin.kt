package io.github.alneb.tankobon.ui

import android.app.Activity
import android.webkit.CookieManager
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.alneb.authelia.Authelia
import io.github.alneb.authelia.AutheliaTrouble
import io.github.alneb.authelia.Next
import io.github.alneb.authelia.SecurityKeys
import io.github.alneb.authelia.Ways
import java.net.URI
import kotlin.coroutines.resume
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine

/** What went wrong, for the person; `refused` is what it says to a proof that was turned down. */
private fun AutheliaTrouble.said(host: String, refused: String): String = when (this) {
  is AutheliaTrouble.Refused -> refused
  is AutheliaTrouble.TooMany -> "Too many tries. Wait ${seconds?.let { "${(it + 59) / 60} min" } ?: "a little"}."
  is AutheliaTrouble.Unreachable -> "$host doesn’t answer."
  is AutheliaTrouble.NeedsPage -> "Your password must be changed first, on the web page."
  is AutheliaTrouble.NoKeys -> "No app on this device could ask for your key. For a YubiKey, Authnkey can. Or use the web page."
  is AutheliaTrouble.Unexpected -> "This app doesn’t understand $host. Try the web page."
}

/** The domain two hosts share, of at least two names: that of a cookie meant for both. */
fun sharedDomain(a: String, b: String): String? {
  val same = a.lowercase().split('.').reversed().zip(b.lowercase().split('.').reversed()).takeWhile { (x, y) -> x == y }.map { it.first }
  return same.takeIf { it.size >= 2 }?.reversed()?.joinToString(".")
}

/** This app's browser forgets every login. */
suspend fun forgetCookies() = suspendCancellableCoroutine { go -> CookieManager.getInstance().removeAllCookies { go.resume(Unit) } }

/** One login, step by step. Of the secrets nothing is written down. */
private class Login(val authelia: Authelia, private val scope: CoroutineScope, private val activity: Activity?, private val pass: suspend () -> Boolean) {
  var password by mutableStateOf("")
  var code by mutableStateOf("")

  /** What can be the second proof, once one is asked for. */
  var ways by mutableStateOf<Ways?>(null)
  var busy by mutableStateOf(false)

  /** The key is waited for. */
  var touch by mutableStateOf(false)
  var wrong by mutableStateOf<String?>(null)

  private fun go(refused: String, step: suspend () -> Unit) {
    if (busy) return
    busy = true
    wrong = null
    scope.launch {
      try {
        step()
      } catch (e: AutheliaTrouble) {
        wrong = e.said(authelia.host, refused)
      }
      busy = false
    }
  }

  private suspend fun done() {
    val cookie = authelia.cookie()
    if (cookie == null) {
      wrong = "This login isn’t for your server’s address."
      return
    }
    forgetCookies()
    val kept = CookieManager.getInstance()
    // For both when it opens both, so that what the proxy sets later takes its place instead of standing beside it.
    val domain = sharedDomain(URI(authelia.address).host, URI(authelia.target).host)?.takeIf { authelia.cookie(authelia.address) == cookie }
    val rest = "; Path=/; HttpOnly; Max-Age=$YEAR" + (domain?.let { "; Domain=$it" } ?: "") + if (authelia.target.startsWith("https:")) "; Secure" else ""
    cookie.split("; ").forEach { kept.setCookie(authelia.target, it + rest) }
    kept.flush()
    // Where it is right, this screen is gone by now.
    if (!pass()) wrong = "${authelia.host} let you in, but your server still doesn’t answer."
  }

  private suspend fun touched(options: String): String? {
    touch = true
    return try {
      SecurityKeys.ask(activity ?: return null, authelia, options)
    } finally {
      touch = false
    }
  }

  private suspend fun byKey() {
    val answer = touched(authelia.keyOptions()) ?: return
    if (authelia.key(answer) == Next.DONE) done()
  }

  private suspend fun after(next: Next) {
    if (next == Next.DONE) return done()
    val can = authelia.ways()
    ways = can
    if (can.key && SecurityKeys.here && (can.prefersKey || !can.code)) byKey()
  }

  fun enter(user: String, remembers: Boolean) {
    if (user.isNotBlank() && password.isNotEmpty()) go("Wrong name or password.") { after(authelia.password(user.trim(), password, remembers)) }
  }

  fun passkey(remembers: Boolean) = go("The passkey wasn’t accepted.") {
    val answer = authelia.passkeyOptions()?.let { touched(it) }
    if (answer != null) after(authelia.passkey(answer, remembers))
  }

  fun key() = go("The key wasn’t accepted.") { byKey() }

  fun sendCode() {
    if (code.isNotBlank()) go("Wrong code.") { if (authelia.code(code) == Next.DONE) done() }
  }

  fun sendPassword() {
    if (password.isNotEmpty()) go("Wrong password.") { if (authelia.secondPassword(password) == Next.DONE) done() }
  }

  /** To the first step again. */
  fun back() {
    ways = null
    code = ""
    wrong = null
  }

  private companion object {
    /** The proxy says when a login ends, not the cookie. */
    const val YEAR = 365 * 86_400
  }
}

/** The sign-in in front of the server, without its web page, which `web` opens. `pass`: whether the server answers now. */
@Composable
fun AutheliaLogin(authelia: Authelia, close: () -> Unit, web: () -> Unit, pass: suspend () -> Boolean) {
  val scope = rememberCoroutineScope()
  val activity = LocalActivity.current
  val asks by rememberUpdatedState(pass)
  val login = remember(authelia, activity) { Login(authelia, scope, activity) { asks() } }
  var user by rememberSaveable { mutableStateOf("") }
  var remembers by rememberSaveable { mutableStateOf(true) }
  val ways = login.ways
  val back = { if (!login.busy || login.touch) if (ways == null) close() else login.back() }
  BackCloses(true, back)
  Column(Modifier.fillMaxSize().imePadding(), horizontalAlignment = Alignment.CenterHorizontally) {
    // Whose password this is.
    Bar(if (ways == null) "Sign in" else "One more step", back, authelia.host)
    Column(Modifier.verticalScroll(rememberScrollState()).widthIn(max = 440.dp).fillMaxWidth().navigationBarsPadding().padding(24.dp), Arrangement.spacedBy(14.dp)) {
      if (ways == null) First(login, user, { user = it }, remembers) { remembers = it } else Second(login, ways)
      Text("Use the web page instead", Modifier.clickable(!login.busy, onClick = web).padding(vertical = 10.dp), color = colours.accent, fontSize = 14.sp)
    }
  }
}

@Composable
private fun Problem(login: Login) = login.wrong?.let { Text(it, color = colours.bad, fontSize = 14.sp) }

/** Name and password, or a passkey for both. */
@Composable
private fun First(login: Login, user: String, name: (String) -> Unit, remembers: Boolean, stay: (Boolean) -> Unit) {
  val passkeys by produceState(false, login) {
    value = SecurityKeys.here && try {
      login.authelia.passkeyOptions() != null
    } catch (_: AutheliaTrouble) {
      false
    }
  }
  val enter = { login.enter(user, remembers) }
  Field(user, name, "User name", type = KeyboardType.Ascii, action = ImeAction.Next)
  Field(login.password, { login.password = it }, "Password", secret = true, type = KeyboardType.Password, action = ImeAction.Go, done = enter)
  Toggle("Stay signed in", remembers, set = stay)
  Problem(login)
  Push(
    if (login.touch) TOUCH else if (login.busy) "Signing in…" else "Sign in", Modifier.fillMaxWidth(), main = true,
    enabled = !login.busy && user.isNotBlank() && login.password.isNotEmpty(), onClick = enter,
  )
  if (passkeys) Push("Use a passkey", Modifier.fillMaxWidth(), enabled = !login.busy, pic = Pic.LOCK) { login.passkey(remembers) }
}

/** The second proof: the key where there is one, and what is typed only when asked for. */
@Composable
private fun Second(login: Login, can: Ways) {
  val key = can.key && SecurityKeys.here
  val typed = can.code || can.password
  var types by remember { mutableStateOf(!key) }
  when {
    !key && !typed -> Text(if (can.key) "Security keys need Android 14 in this app. The web page may take yours." else "Your second step only works on the web page.", color = colours.muted)
    types -> {
      if (can.code) {
        Field(login.code, { login.code = it }, "One-time code", type = KeyboardType.Number, action = ImeAction.Go, done = login::sendCode)
        Push(if (login.busy) "Checking…" else "Send the code", Modifier.fillMaxWidth(), main = true, enabled = !login.busy && login.code.isNotBlank(), onClick = login::sendCode)
      }
      if (can.password) {
        Field(login.password, { login.password = it }, "Password", secret = true, type = KeyboardType.Password, action = ImeAction.Go, done = login::sendPassword)
        Push(if (login.busy) "Checking…" else "Send the password", Modifier.fillMaxWidth(), main = true, enabled = !login.busy && login.password.isNotEmpty(), onClick = login::sendPassword)
      }
    }
    else -> Push(
      if (login.touch) TOUCH else if (login.busy) "Checking…" else "Use your security key", Modifier.fillMaxWidth().heightIn(min = 60.dp), main = true,
      enabled = !login.busy, pic = Pic.LOCK, onClick = login::key,
    )
  }
  Problem(login)
  if (key && typed) {
    Push(if (types) "Use your security key" else if (can.code) "Use a code" else "Use your password", Modifier.fillMaxWidth(), enabled = !login.busy) {
      login.wrong = null
      types = !types
    }
  }
}

private const val TOUCH = "Touch your key"
