package org.openink.screen;

import android.annotation.SuppressLint;
import android.content.Context;
import android.view.View;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.HashMap;
import java.util.Map;

/**
 * Runs {@link ScreenCall}s with Boox's own framework, found by name. The ROM's service runs them with this class
 * too, so the order of Boox's calls is written down once. Not thread-safe: the caller sees to that.
 */
public final class OnyxScreen {
    private static final String HELPER = "android.onyx.ViewUpdateHelper";
    private static final int QUIT = 0, START = 1, DRAW = 2, PAUSE = 3;
    /** The style of a plain line, which Boox's own apps leave behind. */
    private static final int PLAIN = 0;
    /** Outside every screen: clears what was left out before. */
    private static final int[] NOWHERE = {-2, -2, -1, -1};
    /** What Onyx's SDK sends for "no eraser line". */
    private static final int ERASER = 5;

    private static final Class<?> INT = int.class, FLOAT = float.class, BOOL = boolean.class, INTS = int[].class;

    private final Class<?> helper;
    /** Never on a window, so at (0, 0): the framework adds the place of the view it is given to each rectangle. */
    private final View origin;
    private final Map<String, Method> found = new HashMap<>();
    private boolean begun;
    private boolean moving;

    private OnyxScreen(Class<?> helper, View origin) {
        this.helper = helper;
        this.origin = origin;
    }

    /** Null where there is no such framework. */
    @SuppressLint("PrivateApi")
    public static OnyxScreen find(Context context) {
        try {
            return new OnyxScreen(Class.forName(HELPER), new View(context));
        } catch (ReflectiveOperationException | LinkageError e) {
            return null;
        }
    }

    /** Whether this app may use it. Newer Boox firmware hides it from apps that are not on its own list. */
    public boolean open() {
        return method("applyGCOnce") != null && method("setScreenHandWritingPenState", INT) != null;
    }

    /** @return whether the screen was told */
    public boolean run(ScreenCall c) {
        switch (c.op) {
            // The driver knows DU, GC16, A2 and AUTO by themselves; any other kind it ignores unless it comes with a picture.
            case REFRESH: return alone(c.mode) ? refresh(c) : tell("repaintEverything", c.mode);
            case CLEAN: return tell("applyGCOnce") && tell("repaintEverything");
            case MOVING: return moving = tell("applyTransientUpdate", c.mode);
            case STEADY:
                moving = false;
                return tell("clearTransientUpdate", false);
            case LINE_BEGIN: return begin(c);
            // Without a line begun here (the service that had it is gone) only the picture is let through.
            case LINE_SHOW: return tell("enablePost", 1) && begun;
            case LINE_PAUSE: return begun && tell("setScreenHandWritingPenState", PAUSE);
            case LINE_RESUME: return begun && tell("setScreenHandWritingPenState", DRAW);
            case LINE_END: return end();
        }
        throw new AssertionError(c.op);
    }

    /** Leaves the screen as if nobody had asked for anything; for an app that is gone. */
    public void reset() {
        if (begun) end();
        if (moving) run(ScreenCall.plain(ScreenCall.Op.STEADY));
    }

    /** Whether Boox's driver acts on this kind without a new picture (its 0x700c; waveforms 1, 2, 4 and 5 = AUTO). */
    static boolean alone(int mode) {
        int waveform = mode & 0xF;
        return waveform == 1 || waveform == 2 || waveform == 4 || waveform == 5;
    }

    /** The view's own refresh, which Boox leaves open to apps that are not on its list. */
    static boolean refresh(View view, int mode) {
        try {
            View.class.getMethod("refreshScreen", INT).invoke(view, mode);
            return true;
        } catch (ReflectiveOperationException | LinkageError e) {
            return false;
        }
    }

    private boolean refresh(ScreenCall c) {
        try {
            View.class.getMethod("refreshScreen", INT, INT, INT, INT, INT)
                .invoke(origin, c.area[0], c.area[1], c.area[2], c.area[3], c.mode);
            return true;
        } catch (ReflectiveOperationException | LinkageError e) {
            return false;
        }
    }

    private boolean begin(ScreenCall c) {
        // From here on the screen may be half set: end() has to undo it, even after a failure.
        boolean first = !begun;
        begun = true;
        boolean ok = tell("setStrokeStyle", c.mode);
        if (c.params.length > 0) tell("setStrokeParameters", c.mode, c.params.clone());
        if (first) ok &= tell("setScreenHandWritingPenState", START);
        // The framework writes into the arrays it is given.
        ok &= tell("setScreenHandWritingRegionLimit", origin, c.area.clone());
        tell("setScreenHandWritingRegionMode", 0);
        tell("setScreenHandWritingRegionExclude", origin, c.not.length == 0 ? NOWHERE.clone() : c.not.clone());
        ok &= tell("setStrokeWidth", c.width);
        tell("setStrokeColor", c.ink);
        ok &= tell("setScreenHandWritingPenState", DRAW);
        tell("setBrushRawDrawingEnabled", true);
        tell("setEraserRawDrawingEnabled", false, ERASER);
        if (!ok) end();
        return ok;
    }

    private boolean end() {
        begun = false;
        boolean ok = tell("setStrokeStyle", PLAIN);
        ok &= tell("enablePost", 1);
        ok &= tell("setScreenHandWritingPenState", PAUSE);
        ok &= tell("setScreenHandWritingPenState", QUIT);
        return ok;
    }

    private boolean tell(String name, Object... with) {
        Class<?>[] types = new Class<?>[with.length];
        for (int i = 0; i < with.length; i++) types[i] = type(with[i]);
        Method m = method(name, types);
        if (m == null) return false;
        try {
            m.invoke(null, with);
            return true;
        } catch (IllegalAccessException | InvocationTargetException e) {
            return false;
        }
    }

    private static Class<?> type(Object value) {
        if (value instanceof Integer) return INT;
        if (value instanceof Float) return FLOAT;
        if (value instanceof Boolean) return BOOL;
        if (value instanceof View) return View.class;
        if (value instanceof int[]) return INTS;
        if (value instanceof float[]) return float[].class;
        throw new AssertionError(value.getClass());
    }

    private Method method(String name, Class<?>... types) {
        // Of the calls used only repaintEverything comes twice, with and without a kind: the name and the count are the key.
        String key = name + types.length;
        if (found.containsKey(key)) return found.get(key);
        Method m;
        try {
            m = helper.getMethod(name, types);
        } catch (NoSuchMethodException | LinkageError e) {
            m = null;
        }
        found.put(key, m);
        return m;
    }
}
