package io.github.alneb.tankobon

import android.annotation.SuppressLint
import android.view.View
import java.lang.reflect.Method

/** The line under the pen on a BOOX. Its screen can draw the pen's line by itself, long before an app could: here it is
 *  told where, and how wide. The app gets the same line as touches and draws its lasting copy, which is let through once
 *  the writing pauses. All of it is BOOX's own framework, found by name; without it the app's drawing is all there is. */
class QuickInk private constructor(private val view: View, helper: Class<*>) {
  private val int = Int::class.javaPrimitiveType!!
  private val state = helper.getMethod("setScreenHandWritingPenState", int)
  private val post = helper.getMethod("enablePost", int)
  private val width = helper.getMethod("setStrokeWidth", Float::class.javaPrimitiveType)
  private val style = helper.getMethod("setStrokeStyle", int)
  private val region = helper.getMethod("setScreenHandWritingRegionLimit", View::class.java, IntArray::class.java)
  private val one = maybe(helper, "setScreenHandWritingRegionMode", int)
  private val except = maybe(helper, "setScreenHandWritingRegionExclude", View::class.java, IntArray::class.java)
  private val colour = maybe(helper, "setStrokeColor", int)
  private val brush = maybe(helper, "setBrushRawDrawingEnabled", Boolean::class.javaPrimitiveType!!)
  private val eraser = maybe(helper, "setEraserRawDrawingEnabled", Boolean::class.javaPrimitiveType!!, int)
  /** Without these there is no line; the rest only makes it better. */
  private val needed = setOf(state, post, width, style, region)
  private var broken = false
  private var begun = false

  /** The screen draws the pen's line now: the app needn't, and would only slow it. */
  var on = false
    private set
  private val show = Runnable { call(post, 1) }

  private fun maybe(from: Class<*>, name: String, vararg with: Class<*>): Method? = try {
    from.getMethod(name, *with)
  } catch (_: NoSuchMethodException) {
    null
  }

  private fun call(what: Method?, vararg with: Any) {
    if (broken || what == null) return
    try {
      what.invoke(null, *with)
    } catch (_: ReflectiveOperationException) {
      broken = what in needed
    } catch (_: IllegalArgumentException) {
      broken = what in needed
    }
  }

  /** From now on, inside this part of the view (left, top, right, bottom), a line `px` wide. Only
   *  when something changed: it wipes what the app has not drawn yet. */
  fun start(area: IntArray, px: Float, ink: Int) {
    call(style, 0)
    if (!on) call(state, START)
    begun = true
    // The framework writes into the arrays it is given.
    call(region, view, area.clone())
    call(one, 0)
    // One outside the view takes away what was left out before.
    call(except, view, intArrayOf(-2, -2, -1, -1))
    call(width, px)
    call(colour, ink)
    call(state, DRAW)
    call(brush, true)
    call(eraser, false, 5)
    on = !broken
  }

  /** A picture let through now would hide the line being written. */
  fun down() {
    view.removeCallbacks(show)
  }

  /** The app's own picture once the pen rests, so that a word is drawn over once and not at each stroke. */
  fun up() {
    view.removeCallbacks(show)
    if (on) view.postDelayed(show, REST_MS)
  }

  /** The screen is the app's again. */
  fun stop() {
    view.removeCallbacks(show)
    if (!begun) return
    begun = false
    on = false
    // Also after a call that failed: the screen must not be left with half of it.
    broken = false
    call(style, 0)
    call(post, 1)
    call(state, PAUSE)
    call(state, QUIT)
  }

  companion object {
    private const val QUIT = 0
    private const val START = 1
    private const val DRAW = 2
    private const val PAUSE = 3

    /** What BOOX's own notes wait. */
    private const val REST_MS = 500L

    fun on(view: View): QuickInk? = try {
      @SuppressLint("PrivateApi")
      val helper = Class.forName("android.onyx.ViewUpdateHelper")
      QuickInk(view, helper)
    } catch (_: ReflectiveOperationException) {
      null
    } catch (_: LinkageError) {
      null
    }
  }
}
