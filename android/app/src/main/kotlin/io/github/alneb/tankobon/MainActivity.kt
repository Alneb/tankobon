package io.github.alneb.tankobon

import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.view.KeyEvent
import android.view.MotionEvent
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import io.github.alneb.tankobon.ui.Look
import io.github.alneb.tankobon.ui.Shell
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
  /** A notification of new chapters was tapped. */
  private val toUpdates = MutableStateFlow(false)

  /** What the volume and page keys do while the reader is open: +1 is on, -1 is back. */
  var keys: ((Int) -> Unit)? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    val bars = if (Eink.on) SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT) else SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT)
    enableEdgeToEdge(bars, bars)
    super.onCreate(savedInstanceState)
    val app = application as App
    toUpdates.value = savedInstanceState == null && intent.getBooleanExtra(UPDATES, false)
    lifecycleScope.launch {
      repeatOnLifecycle(Lifecycle.State.STARTED) {
        app.askAccess()
        app.updates.look()
        app.reading.send()
        app.loaded.await()
        app.notes.sync()
      }
    }
    setContent { Look(app.prefs.theme) { Shell(toUpdates) } }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    if (intent.getBooleanExtra(UPDATES, false)) toUpdates.value = true
  }

  override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
    val way = way(keyCode, (application as App).prefs.reader.volumeKeys)
    val does = keys
    if (way == 0 || does == null) return super.onKeyDown(keyCode, event)
    does(way)
    return true
  }

  override fun dispatchTouchEvent(event: MotionEvent): Boolean {
    noticePen(event)
    return super.dispatchTouchEvent(event)
  }

  override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean {
    noticePen(event)
    return super.dispatchGenericMotionEvent(event)
  }

  private fun noticePen(event: MotionEvent) {
    val prefs = (application as App).prefs
    if (!prefs.penSeen && event.getToolType(0) in setOf(MotionEvent.TOOL_TYPE_STYLUS, MotionEvent.TOOL_TYPE_ERASER)) prefs.penSeen = true
  }

  // Else the volume's own sound and bar come when the key is let go.
  override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean =
    (keys != null && way(keyCode, (application as App).prefs.reader.volumeKeys) != 0) || super.onKeyUp(keyCode, event)

  companion object {
    const val UPDATES = "updates"
  }
}

/** Which way a key turns: the page keys of a reader or a keyboard always, the volume keys when wanted. */
fun way(key: Int, volume: Boolean): Int = when (key) {
  KeyEvent.KEYCODE_PAGE_DOWN, KeyEvent.KEYCODE_SPACE -> 1
  KeyEvent.KEYCODE_PAGE_UP -> -1
  KeyEvent.KEYCODE_VOLUME_DOWN -> if (volume) 1 else 0
  KeyEvent.KEYCODE_VOLUME_UP -> if (volume) -1 else 0
  else -> 0
}
