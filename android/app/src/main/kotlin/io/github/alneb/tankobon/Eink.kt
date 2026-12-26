package io.github.alneb.tankobon

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.SystemClock
import android.view.View
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** What an e-ink screen needs besides its look. The calls are those of BOOX's own framework, found by name, and nothing
 *  happens where they are missing; other e-ink screens refresh by themselves. The numbers are the framework's update
 *  modes: the low four bits name the waveform, the rest are flags. */
object Eink {
  /** REGAL: takes most ghosts away without the black flash. */
  const val CALM = 6

  /** GC16, the whole screen, waited for: the black flash that takes every ghost away. */
  const val FULL = 0x62

  /** A2 with dither: fast and coarse, for something that moves. */
  const val FAST = 0x904

  /** The screen's helper, on a BOOX. */
  private val helper: Class<*>? = try {
    @SuppressLint("PrivateApi")
    Class.forName("android.onyx.ViewUpdateHelper")
  } catch (_: ReflectiveOperationException) {
    null
  } catch (_: LinkageError) {
    null
  }

  val boox = helper != null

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

  /** What the helper lets this app do. Newer BOOX firmware hides it from apps that are not on its own list. */
  enum class Access { NONE, HIDDEN, OPEN }

  val access: Access by lazy {
    when {
      helper == null -> Access.NONE
      runCatching { helper!!.getMethod("applyGCOnce") }.isSuccess -> Access.OPEN
      else -> Access.HIDDEN
    }
  }

  private fun helped(name: String, vararg with: Pair<Class<*>, Any>): Boolean = try {
    helper?.getMethod(name, *with.map { it.first }.toTypedArray())?.invoke(null, *with.map { it.second }.toTypedArray())
    helper != null
  } catch (_: ReflectiveOperationException) {
    false
  } catch (_: LinkageError) {
    false
  }

  private fun refresh(view: View, mode: Int) {
    try {
      View::class.java.getMethod("refreshScreen", Int::class.javaPrimitiveType).invoke(view, mode)
    } catch (_: ReflectiveOperationException) {
      view.invalidate()
    } catch (_: LinkageError) {
      view.invalidate()
    }
  }

  private val calm = Pace(5_000)

  /** After another screen or a scroll. Often is worse than a faint ghost, so at most every five seconds. */
  fun settle(view: View) {
    if (on && calm.may(SystemClock.elapsedRealtime())) view.postDelayed({ refresh(view, CALM) }, DRAWN_MS)
  }

  /** After a turned page, which is a whole new screen: always, once it is drawn. */
  fun turned(view: View) {
    if (!on) return
    calm.now(SystemClock.elapsedRealtime())
    view.postDelayed({ refresh(view, CALM) }, DRAWN_MS)
  }

  /** The flashing one, only when the person asks for it. */
  fun clear(view: View) {
    if (helped("applyGCOnce") && helped("repaintEverything")) view.invalidate() else refresh(view, FULL)
  }

  /** While something scrolls the screen draws fast and coarse, then properly again. */
  fun moving(view: View, moves: Boolean) {
    if (!on) return
    if (moves) {
      helped("applyTransientUpdate", Int::class.javaPrimitiveType!! to FAST)
    } else {
      helped("clearTransientUpdate", Boolean::class.javaPrimitiveType!! to false)
      settle(view)
    }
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
