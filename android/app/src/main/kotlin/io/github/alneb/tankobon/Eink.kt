package io.github.alneb.tankobon

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.SystemClock
import android.view.View
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.openink.screen.EinkScreen
import org.openink.screen.UpdateModes

/** What an e-ink screen needs besides its look, and when. How it is reached is openink's business (org.openink.screen). */
object Eink {
  /** BOOX's own framework is here. */
  val boox = runCatching { Class.forName("android.onyx.ViewUpdateHelper") }.isSuccess

  /** A device known to have an e-ink screen. */
  val known = boox || Build.MANUFACTURER.orEmpty().lowercase() in setOf("onyx", "boyue", "bigme", "meebook")

  /** What the person says it is, `on` or `off`; anything else: as the device is known. */
  var choice by mutableStateOf("auto")

  /** Whether this app looks and moves as an e-ink screen wants it. */
  val on get() = when (choice) {
    "on" -> true
    "off" -> false
    else -> known
  }

  /** Newer BOOX firmware hides its fast line from apps that are not on its own list. */
  fun hidden(c: Context) = EinkScreen.get(c).way() == EinkScreen.Way.BOOX_HIDDEN

  private fun refresh(view: View) = EinkScreen.get(view.context).refresh(view, UpdateModes.CALM)

  private val calm = Pace(5_000)

  /** After another screen or a scroll. Often is worse than a faint ghost, so at most every five seconds. */
  fun settle(view: View) {
    if (on && calm.may(SystemClock.elapsedRealtime())) view.postDelayed({ refresh(view) }, DRAWN_MS)
  }

  /** After a turned page, which is a whole new screen: always, once it is drawn. */
  fun turned(view: View) {
    if (!on) return
    calm.now(SystemClock.elapsedRealtime())
    view.postDelayed({ refresh(view) }, DRAWN_MS)
  }

  /** Another screen altogether, as the reader opened or shut: one flash, or the last one shines through. */
  fun arrived(view: View) {
    if (!on) return
    calm.now(SystemClock.elapsedRealtime())
    EinkScreen.get(view.context).arrived(view)
  }

  /** The flashing one, only when the person asks for it. */
  fun clear(view: View) = EinkScreen.get(view.context).clean(view)

  /** While something scrolls the screen draws fast and coarse, then properly again. */
  fun moving(view: View, moves: Boolean) {
    if (!on) return
    EinkScreen.get(view.context).moving(moves)
    if (!moves) turned(view)
  }

  /** Asks the BOOX to put this app on its list, and starts it again, as the list is read when an app starts. It is a
   *  setting of the device's own, so only when the person says so. */
  fun askAccess(from: Activity) {
    from.sendBroadcast(Intent("com.onyx.action.disable_restriction").putExtra("package", from.packageName))
    from.window.decorView.postDelayed({ restart(from) }, 800)
  }

  private fun restart(context: Context) {
    val open = context.packageManager.getLaunchIntentForPackage(context.packageName)?.component ?: return
    context.startActivity(Intent.makeRestartActivityTask(open))
    Runtime.getRuntime().exit(0)
  }

  /** The page has to be on the screen before it is refreshed. */
  private const val DRAWN_MS = 60L
}

/** Something that may happen once in `every` milliseconds. */
class Pace(private val every: Long) {
  private var last: Long? = null

  fun now(at: Long) {
    last = at
  }

  fun may(at: Long): Boolean {
    if (last?.let { at - it < every } == true) return false
    last = at
    return true
  }
}

/** Whether this turn, the `turns`th, ends with a refresh. `every` 0: none does. */
fun refreshes(turns: Int, every: Int) = every > 0 && turns % every == 0
