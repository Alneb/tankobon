package org.openink.screen;

import android.content.Context;
import android.net.Uri;
import android.os.Bundle;
import java.util.OptionalInt;

/**
 * The front light, through the ROM's service (docs/OPENINK-SYS.md). It waits for the lamp, up to 0.3 s for each value:
 * never on the main thread. An app without the permission, or on another ROM, gets null.
 */
public final class FrontLight {
    private static final Uri URI = Uri.parse("content://org.openink.sys.light");

    /** In the lamp's own steps, 0 (off) to the maximum. */
    public final int brightness, warmth, maxBrightness, maxWarmth;
    /** False when the lamp did not follow, as while the tablet sleeps. */
    public final boolean applied;

    private FrontLight(Bundle b) {
        brightness = b.getInt("brightness");
        warmth = b.getInt("warmth");
        maxBrightness = b.getInt("max_brightness");
        maxWarmth = b.getInt("max_warmth");
        applied = b.getBoolean("applied");
    }

    public static FrontLight get(Context context) {
        return call(context, "get", null);
    }

    /** Empty: leave that one as it is. */
    public static FrontLight set(Context context, OptionalInt brightness, OptionalInt warmth) {
        Bundle b = new Bundle();
        brightness.ifPresent(v -> b.putInt("brightness", v));
        warmth.ifPresent(v -> b.putInt("warmth", v));
        return call(context, "set", b);
    }

    private static FrontLight call(Context context, String method, Bundle extras) {
        try {
            Bundle b = context.getContentResolver().call(URI, method, null, extras);
            return b == null ? null : new FrontLight(b);
        } catch (IllegalArgumentException | IllegalStateException | SecurityException e) {
            return null;   // no such service, not allowed, or the lamp cannot be reached
        }
    }
}
