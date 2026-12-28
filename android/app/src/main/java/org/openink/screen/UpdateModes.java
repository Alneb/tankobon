package org.openink.screen;

/** The update modes apps need, as Boox's EINK_* number: the low four bits name the waveform, the rest are flags. */
public final class UpdateModes {
    /** REGAL: takes most ghosts away without the black flash. Boox can only do it for the whole screen, with a new picture. */
    public static final int CALM = 6;
    /** GC16, the whole rectangle, waited for: the black flash that takes every ghost away. */
    public static final int FULL = 0x62;
    /** A2 with dither: fast and coarse, for something that moves. */
    public static final int FAST = 0x904;

    /** Flags an app may set: all known ones but the shutdown pair (0x500000) and handwriting's own (0x80000). */
    private static final int FLAGS = 0x10 | 0x20 | 0x40 | 0x80 | 0x100 | 0x200 | 0x400 | 0x800 | 0x1000 | 0x1000000 | 0x2000000;
    /** DU, GC16, GC4, A2, AUTO, REGAL, DU4, REGAL_PLUS, GCC16, DEEP_GC16; INIT (0) is the panel's own. */
    private static final int WAVEFORMS = 1 << 1 | 1 << 2 | 1 << 3 | 1 << 4 | 1 << 5 | 1 << 6 | 1 << 8 | 1 << 9 | 1 << 11 | 1 << 12;

    private UpdateModes() {}

    static boolean allowed(int mode) {
        return (mode & ~(FLAGS | 0xF)) == 0 && (WAVEFORMS >> (mode & 0xF) & 1) != 0;
    }
}
