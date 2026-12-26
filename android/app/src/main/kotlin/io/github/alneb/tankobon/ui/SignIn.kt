package io.github.alneb.tankobon.ui

import android.annotation.SuppressLint
import android.webkit.CookieManager
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewFeature
import io.github.alneb.authelia.Authelia
import io.github.alneb.authelia.AutheliaTrouble
import io.github.alneb.tankobon.App
import io.github.alneb.tankobon.Me
import io.github.alneb.tankobon.serverAt
import java.io.IOException
import kotlinx.coroutines.launch

private fun App.enter(server: String, token: String?, me: Me) {
  prefs.token = token
  prefs.access = me.access
  prefs.server = server
  net.signedOut.value = false
  lookForChapters()
  changes.value++
}

/** The first screen: which server, and in. */
@Composable
fun SignIn() {
  val app = app
  val scope = rememberCoroutineScope()
  var address by rememberSaveable { mutableStateOf("") }
  var token by rememberSaveable { mutableStateOf("") }
  var withToken by rememberSaveable { mutableStateOf(false) }
  var error by remember { mutableStateOf<String?>(null) }
  var busy by remember { mutableStateOf(false) }
  var page by rememberSaveable { mutableStateOf<String?>(null) }

  page?.let { server ->
    Gate(server, { page = null }) { app.enter(server, null, it) }
    return
  }

  fun go() {
    val server = serverAt(address)
    if (server == null) {
      error = "That is not an address."
      return
    }
    val key = token.trim().takeIf { withToken && it.isNotEmpty() }
    busy = true
    error = null
    scope.launch {
      try {
        val me = app.net.probe(server, key)
        when {
          me != null -> app.enter(server, key, me)
          key != null -> error = "The server doesn’t take this token."
          else -> page = server
        }
      } catch (e: IOException) {
        error = "Nothing answers at $server (${e.message ?: "no connection"})."
      }
      busy = false
    }
  }

  Column(
    Modifier.fillMaxSize().systemBarsPadding().imePadding().verticalScroll(rememberScrollState()).padding(24.dp),
    Arrangement.Center, Alignment.CenterHorizontally,
  ) {
    Column(Modifier.widthIn(max = 420.dp).fillMaxWidth(), Arrangement.spacedBy(14.dp)) {
      Text("tankobon", color = colours.ink, fontSize = 30.sp, fontWeight = FontWeight.SemiBold)
      Text("Your manga, from your own server.", color = colours.muted)
      Spacer(Modifier.height(8.dp))
      Field(address, { address = it }, "manga.example.org", type = KeyboardType.Uri, action = if (withToken) ImeAction.Next else ImeAction.Go, done = { if (!withToken) go() })
      if (withToken) Field(token, { token = it }, "App token", secret = true, type = KeyboardType.Password, action = ImeAction.Go, done = ::go)
      error?.let { Text(it, color = colours.bad, fontSize = 14.sp) }
      Push(if (busy) "Connecting…" else "Connect", Modifier.fillMaxWidth(), main = true, enabled = !busy && address.isNotBlank(), onClick = ::go)
      Text(
        if (withToken) "Sign in with the server’s own page instead" else "I have an app token",
        Modifier.clickable { withToken = !withToken }.padding(vertical = 8.dp), color = colours.accent, fontSize = 14.sp,
      )
    }
  }
}

/** What stands in front of the server: the app's own screen where it speaks Authelia's language, else its web page. */
@Composable
private fun Gate(server: String, close: () -> Unit, enter: (Me) -> Unit) {
  val app = app
  var found by remember { mutableStateOf<Authelia?>(null) }
  var web by rememberSaveable { mutableStateOf<Boolean?>(null) }
  LaunchedEffect(server) {
    if (web == true) return@LaunchedEffect
    found = try {
      Authelia.inFrontOf("$server/api/me")
    } catch (_: AutheliaTrouble) {
      null
    }
    web = found == null
  }
  val authelia = found
  Box(Modifier.fillMaxSize().background(colours.panel)) {
    when {
      web == true -> SignInPage(server, close, enter)
      authelia != null -> AutheliaLogin(authelia, close, { web = true }) {
        try {
          app.net.probe(server, null)?.let(enter) != null
        } catch (_: IOException) {
          false
        }
      }
      else -> {
        BackCloses(true, close)
        Waiting()
      }
    }
  }
}

/** The sign-in page in front of the server, as a browser shows it, until the server itself answers behind it. */
@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun SignInPage(server: String, close: () -> Unit, enter: (Me) -> Unit) {
  val app = app
  var loaded by remember { mutableIntStateOf(0) }
  LaunchedEffect(loaded) {
    if (loaded == 0) return@LaunchedEffect
    CookieManager.getInstance().flush()
    try {
      app.net.probe(server, null)?.let(enter)
    } catch (_: IOException) {
      // The page itself says so.
    }
  }
  // One left from another way in would stand beside the new one.
  var clean by remember { mutableStateOf(false) }
  LaunchedEffect(Unit) {
    forgetCookies()
    clean = true
  }
  BackCloses(true, close)
  if (!clean) return
  Column(Modifier.fillMaxSize().background(colours.panel).imePadding()) {
    Bar("Sign in", close, server.substringAfter("://"))
    AndroidView(
      { context ->
        WebView(context).apply {
          settings.javaScriptEnabled = true
          settings.domStorageEnabled = true
          // Passkeys and security keys, as in a browser: the page's own address is what they are asked for.
          if (WebViewFeature.isFeatureSupported(WebViewFeature.WEB_AUTHENTICATION)) {
            WebSettingsCompat.setWebAuthenticationSupport(settings, WebSettingsCompat.WEB_AUTHENTICATION_SUPPORT_FOR_BROWSER)
          }
          webViewClient = object : WebViewClient() {
            override fun onPageFinished(view: WebView, url: String) {
              loaded++
            }
          }
          loadUrl("$server/")
        }
      },
      Modifier.weight(1f).fillMaxWidth(),
      onRelease = { it.destroy() },
    )
  }
}

/** Over the screens when the sign-in has run out. */
@Composable
fun SignInAgain() {
  val app = app
  var open by rememberSaveable { mutableStateOf(false) }
  val server = app.prefs.server ?: return
  if (open) {
    androidx.compose.ui.window.Dialog({ open = false }, androidx.compose.ui.window.DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
      Gate(server, { open = false }) {
        open = false
        app.enter(server, null, it)
      }
    }
  }
  Row(
    Modifier.fillMaxWidth().background(colours.warn).clickable { open = true }.statusBarsPadding().padding(horizontal = 16.dp, vertical = 10.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Text("You are signed out. What is here still opens.", Modifier.weight(1f), color = colours.panel, fontSize = 14.sp)
    Text("Sign in", color = colours.panel, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
  }
}
