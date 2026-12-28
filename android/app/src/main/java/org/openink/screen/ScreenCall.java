package org.openink.screen;

import java.nio.BufferUnderflowException;
import java.nio.ByteBuffer;
import java.util.Objects;

/**
 * One request to the e-ink screen, the same in an app and in the ROM's screen service, with its wire form.
 * All rectangles are screen pixels. Whatever {@link #decode} returns has passed the same checks as a call
 * built here, so the service never hands an unchecked number on.
 */
public final class ScreenCall {
    /** What is asked. The order is the wire: only ever add at the end. */
    public enum Op {
        /** Draw one rectangle again with an update mode. */
        REFRESH,
        /** Draw everything again with the black flash. */
        CLEAN,
        /** Every update in this mode until {@link #STEADY}, for something that moves. */
        MOVING,
        STEADY,
        /** The screen draws the pen's line by itself inside the area. */
        LINE_BEGIN,
        /** Let the app's own picture through, over the line. */
        LINE_SHOW,
        LINE_PAUSE,
        LINE_RESUME,
        LINE_END;

        private static final Op[] ALL = values();
    }

    public static final byte VERSION = 1;
    /** SurfaceFlinger keeps 256 rectangles of each kind (SF-ONYX.md): more must never reach it. */
    public static final int MAX_RECTS = 256;
    private static final int MAX_PARAMS = 16;
    private static final int MAX_WIDTH = 1000;
    private static final int[] NO_INTS = {};
    private static final float[] NO_FLOATS = {};

    public final Op op;
    /** REFRESH: left, top, width, height. LINE_BEGIN: left, top, right, bottom of each part that takes ink. */
    final int[] area;
    /** LINE_BEGIN: left, top, right, bottom of each part that takes none. */
    final int[] not;
    /** REFRESH and MOVING: the update mode. LINE_BEGIN: the stroke style. */
    final int mode;
    final int ink;
    final float width;
    final float[] params;

    private ScreenCall(Op op, int[] area, int[] not, int mode, int ink, float width, float[] params) {
        this.op = op;
        this.area = area.clone();
        this.not = not.clone();
        this.mode = mode;
        this.ink = ink;
        this.width = width;
        this.params = params.clone();
        check();
    }

    public static ScreenCall refresh(int left, int top, int width, int height, int mode) {
        return new ScreenCall(Op.REFRESH, new int[] {left, top, width, height}, NO_INTS, mode, 0, 0, NO_FLOATS);
    }

    public static ScreenCall moving(int mode) {
        return new ScreenCall(Op.MOVING, NO_INTS, NO_INTS, mode, 0, 0, NO_FLOATS);
    }

    public static ScreenCall lineBegin(int[] area, int[] not, int style, int ink, float width, float[] params) {
        return new ScreenCall(Op.LINE_BEGIN, area, not, style, ink, width, params);
    }

    /** A request without numbers. */
    public static ScreenCall plain(Op op) {
        return new ScreenCall(op, NO_INTS, NO_INTS, 0, 0, 0, NO_FLOATS);
    }

    /** Whether it is about the pen's line, which one app at a time has. */
    public boolean isLine() {
        switch (op) {
            case REFRESH: case CLEAN: case MOVING: case STEADY: return false;
            case LINE_BEGIN: case LINE_SHOW: case LINE_PAUSE: case LINE_RESUME: case LINE_END: return true;
        }
        throw new AssertionError(op);
    }

    private void check() {
        switch (op) {
            case REFRESH:
                need(area.length == 4 && area[2] > 0 && area[3] > 0, "an empty rectangle");
                needMode();
                return;
            case MOVING:
                needMode();
                return;
            case LINE_BEGIN:
                need(area.length > 0 && area.length % 4 == 0 && area.length <= 4 * MAX_RECTS, "bad area");
                need(not.length % 4 == 0 && not.length <= 4 * MAX_RECTS, "bad left-out area");
                need(mode >= 0 && mode <= 15, "bad style");
                need(width > 0 && width <= MAX_WIDTH, "bad width");   // also refuses NaN
                need(params.length <= MAX_PARAMS, "too many pen parameters");
                for (float p : params) need(Math.abs(p) <= 1e6f, "bad pen parameter");
                return;
            case CLEAN: case STEADY: case LINE_SHOW: case LINE_PAUSE: case LINE_RESUME: case LINE_END:
                return;
        }
        throw new AssertionError(op);
    }

    /** The shutdown bits and the undefined ones stay out of an app's reach. */
    private void needMode() {
        need(UpdateModes.allowed(mode), "bad update mode");
    }

    private static void need(boolean ok, String otherwise) {
        if (!ok) throw new IllegalArgumentException(otherwise);
    }

    public byte[] encode() {
        ByteBuffer b = ByteBuffer.allocate(2 + 4 * (6 + area.length + not.length + params.length));
        b.put(VERSION).put((byte) op.ordinal()).putInt(mode).putInt(ink).putFloat(width);
        b.putInt(area.length).putInt(not.length).putInt(params.length);
        for (int v : area) b.putInt(v);
        for (int v : not) b.putInt(v);
        for (float v : params) b.putFloat(v);
        return b.array();
    }

    /** @throws IllegalArgumentException for anything {@link #encode} would not have written */
    public static ScreenCall decode(byte[] wire) {
        ByteBuffer b = ByteBuffer.wrap(Objects.requireNonNull(wire));
        try {
            need(b.get() == VERSION, "another version");
            int code = b.get();
            need(code >= 0 && code < Op.ALL.length, "unknown request");
            int mode = b.getInt(), ink = b.getInt();
            float width = b.getFloat();
            int[] area = new int[count(b, 4 * MAX_RECTS)], not = new int[count(b, 4 * MAX_RECTS)];
            float[] params = new float[count(b, MAX_PARAMS)];
            for (int i = 0; i < area.length; i++) area[i] = b.getInt();
            for (int i = 0; i < not.length; i++) not[i] = b.getInt();
            for (int i = 0; i < params.length; i++) params[i] = b.getFloat();
            need(!b.hasRemaining(), "too long");
            return new ScreenCall(Op.ALL[code], area, not, mode, ink, width, params);
        } catch (BufferUnderflowException e) {
            throw new IllegalArgumentException("too short", e);
        }
    }

    private static int count(ByteBuffer b, int most) {
        int n = b.getInt();
        need(n >= 0 && n <= most, "bad count");
        return n;
    }

    @Override public String toString() {
        return op + (op == Op.REFRESH || op == Op.MOVING ? " 0x" + Integer.toHexString(mode) : "");
    }
}
