package org.openink.screen;

import android.view.View;
import java.util.Arrays;
import org.openink.screen.ScreenCall.Op;

/**
 * The pen's line, drawn by the screen long before an app could. The app gets the same line as touches and draws its
 * lasting copy, which is let through once the writing pauses. Start it when the view is laid out, stop it when the
 * view leaves the screen or loses the window. Main thread only.
 */
public final class QuickLine {
    /** Boox's own notes wait half a second. That draws the page again at each pause between two words (the owner, 2026-12-28). */
    static final long REST_MS = 2000;
    static final long FRAME_MS = 16;

    private final EinkScreen screen;
    private final View view;
    private final Runnable show = () -> tell(Op.LINE_SHOW);
    private boolean on;
    /** What the screen was last told: telling it the same again clears the line it has just drawn. */
    private byte[] told;

    QuickLine(EinkScreen screen, View view) {
        this.screen = screen;
        this.view = view;
    }

    /** The screen draws the line now: the app needn't, and would only slow it. */
    public boolean on() {
        return on;
    }

    /**
     * The line of this pen inside {@code area} and outside {@code not} (left, top, right, bottom of each part, in the view's
     * pixels). Call it as often as you like: the screen is told only when something changed.
     *
     * @param style  {@code LivePen.sfStyle}
     * @param width  {@code LivePen.sfWidth}
     * @param params {@code LivePen.sfParams}
     * @return whether the screen draws it
     */
    public boolean start(int[] area, int[] not, int style, float width, float[] params, int ink) {
        int[] at = new int[2];
        view.getLocationOnScreen(at);
        ScreenCall call = ScreenCall.lineBegin(moved(area, at), moved(not, at), style, ink, width, params);
        byte[] now = call.encode();
        if (on && Arrays.equals(now, told)) return true;
        boolean before = on;
        on = screen.send(call);
        told = on ? now : null;
        // Another pen or colour: the bar that shows it must not wait for the writing to rest.
        if (before && on) {
            view.removeCallbacks(show);
            view.postDelayed(show, FRAME_MS);
        }
        return on;
    }

    /** The pen touches: a picture let through now would hide the line being written. */
    public void down() {
        view.removeCallbacks(show);
    }

    /** The pen is up: the app's own picture once it rests, so that a word is drawn over once and not at each stroke. */
    public void up() {
        view.removeCallbacks(show);
        if (on) view.postDelayed(show, REST_MS);
    }

    /** The page changed otherwise than by the pen. Shown once the view has drawn it: sooner, the page from before would be. */
    public void repaint() {
        if (!on) return;
        view.removeCallbacks(show);
        tell(Op.LINE_PAUSE);
        view.postOnAnimation(() -> view.postDelayed(() -> {
            if (!on) return;   // stop() has let it through already
            tell(Op.LINE_SHOW);
            tell(Op.LINE_RESUME);
        }, FRAME_MS));
    }

    /** The screen is the app's again. */
    public void stop() {
        view.removeCallbacks(show);
        if (!on) return;
        on = false;
        screen.send(ScreenCall.plain(Op.LINE_END));
    }

    private void tell(Op op) {
        if (on && !screen.send(ScreenCall.plain(op))) on = false;
    }

    private static int[] moved(int[] rects, int[] by) {
        int[] out = rects.clone();
        for (int i = 0; i < out.length; i++) out[i] += by[i % 2];
        return out;
    }
}
