package org.openink.screen;

import android.content.Context;
import android.graphics.Rect;
import android.view.View;

/**
 * The e-ink screen, for an app that must run anywhere. Which way it is reached is found out at run time: the ROM's own
 * service ({@code org.openink.sys}), else Boox's framework, else not at all. Then nothing is refreshed but the view is
 * drawn again, and there is no {@link #line}. docs/APP-LIBRARY.md has examples. Main thread only.
 */
public final class EinkScreen {
    /** How the screen is reached now. */
    public enum Way {
        SERVICE,
        BOOX,
        /** Boox's framework is there but hides itself from this app; only a view's own refresh works. */
        BOOX_HIDDEN,
        NONE
    }

    private static EinkScreen instance;

    /** Between two flashes: one leads through several screens at times. */
    static final long APART_MS = 1500;
    /** Until a new screen is drawn, with its pictures. */
    static final long DRAWN_MS = 250;

    private Long flashed;
    private final OnyxScreen onyx;
    private volatile ScreenLink service;

    EinkScreen(OnyxScreen onyx) {
        this.onyx = onyx;
    }

    /** The app's one screen. The first call asks for the service in the background; until it answers, Boox's way is used. */
    public static synchronized EinkScreen get(Context context) {
        if (instance == null) {
            Context app = context.getApplicationContext();
            instance = new EinkScreen(OnyxScreen.find(app));
            ServiceLink.connect(app, instance);
        }
        return instance;
    }

    void use(ScreenLink link) {
        service = link;
    }

    /** Called from any thread when the link's other end is gone. */
    void lost(ScreenLink link) {
        if (service == link) service = null;
    }

    public Way way() {
        if (service != null) return Way.SERVICE;
        if (onyx == null) return Way.NONE;
        return onyx.open() ? Way.BOOX : Way.BOOX_HIDDEN;
    }

    /** What the view shows, drawn again with one of {@link UpdateModes}. Call it once the view has drawn. */
    public void refresh(View view, int mode) {
        Rect r = new Rect();
        if ((service != null || onyx != null && onyx.open()) && view.getGlobalVisibleRect(r) && !r.isEmpty()) {
            // getGlobalVisibleRect is the window's: the window may not start at the screen's corner.
            int[] window = new int[2], screen = new int[2];
            view.getLocationInWindow(window);
            view.getLocationOnScreen(screen);
            r.offset(screen[0] - window[0], screen[1] - window[1]);
            if (send(ScreenCall.refresh(r.left, r.top, r.width(), r.height(), mode))) return;
        }
        if (onyx == null || !OnyxScreen.refresh(view, mode)) view.invalidate();
    }

    /** The flash that takes every ghost away. */
    public void clean(View view) {
        if (send(ScreenCall.plain(ScreenCall.Op.CLEAN))) {
            view.invalidate();
        } else {
            refresh(view, UpdateModes.FULL);
        }
    }

    /**
     * A wholly other screen (a book opened, a text laid out anew): the flash, once it is drawn, so that nothing of the last one
     * shines through. Not for menus and never while somebody writes. A second within a moment is a calm refresh.
     */
    public void arrived(View view) {
        if (way() == Way.NONE) return;
        long now = System.nanoTime() / 1_000_000;
        boolean flash = flashed == null || now - flashed >= APART_MS;
        if (flash) flashed = now;
        view.postDelayed(() -> { if (flash) clean(view); else refresh(view, UpdateModes.CALM); }, DRAWN_MS);
    }

    /** A window of ours is gone from this part of the screen: its ghost too, without a flash. Call it once the rest is drawn. */
    public void left(int left, int top, int width, int height) {
        if (width > 0 && height > 0 && way() != Way.NONE) send(ScreenCall.refresh(left, top, width, height, UpdateModes.CALM));
    }

    /** True while something moves: drawn fast and coarse. False: properly again; refresh the view afterwards. */
    public void moving(boolean moves) {
        send(moves ? ScreenCall.moving(UpdateModes.FAST) : ScreenCall.plain(ScreenCall.Op.STEADY));
    }

    /** The line under the pen, drawn by the screen itself; null where it cannot. Asking costs nothing: ask again when a view appears. */
    public QuickLine line(View view) {
        Way way = way();
        return way == Way.SERVICE || way == Way.BOOX ? new QuickLine(this, view) : null;
    }

    /** Through the service, or through Boox's framework when there is none or it has just gone. */
    boolean send(ScreenCall call) {
        ScreenLink s = service;
        if (s != null) {
            switch (s.send(call)) {
                case DONE: return true;
                case REFUSED: return false;
                case GONE: lost(s);
            }
        }
        return onyx != null && onyx.run(call);
    }
}
