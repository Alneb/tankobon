package org.openink.screen;

import android.content.ContentProviderClient;
import android.content.Context;
import android.net.Uri;
import android.os.Binder;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Parcel;
import android.os.RemoteException;
import android.util.Log;

/** The binder of the ROM's screen service. */
public final class ServiceLink implements ScreenLink {
    public static final Uri URI = Uri.parse("content://org.openink.sys.screen");
    public static final String CONNECT = "connect";
    /** Extra: a binder of the app's, by which the service notices that the app is gone. */
    public static final String CLIENT = "client";
    /** Answer: the service's binder; absent when it cannot reach the screen itself. */
    public static final String SCREEN = "screen";
    /** The one transaction: a byte array, {@link ScreenCall#encode}; answered with 1 when the screen was told. Waited for: a
     *  one-way call could be overtaken by a later one. */
    public static final int CALL = IBinder.FIRST_CALL_TRANSACTION;

    private static final String TAG = "openink-screen";

    /** Held open: it keeps the service's process running, and in order of importance next to the app's. */
    private final ContentProviderClient held;
    private final IBinder screen;

    private ServiceLink(ContentProviderClient held, IBinder screen) {
        this.held = held;
        this.screen = screen;
    }

    /** Starting the service's process takes a moment, so never on the caller's thread. */
    static void connect(Context app, EinkScreen to) {
        new Thread(() -> {
            try {
                ServiceLink link = open(app, to);
                if (link != null) to.use(link);
            } catch (RemoteException | RuntimeException e) {
                Log.i(TAG, "no screen service: " + e);   // another ROM, or this app may not
            }
        }, TAG).start();
    }

    private static ServiceLink open(Context app, EinkScreen to) throws RemoteException {
        ContentProviderClient c = app.getContentResolver().acquireUnstableContentProviderClient(URI);
        if (c == null) return null;
        ServiceLink link = null;
        try {
            Bundle me = new Bundle();
            me.putBinder(CLIENT, new Binder());
            Bundle got = c.call(CONNECT, null, me);
            IBinder screen = got == null ? null : got.getBinder(SCREEN);
            if (screen == null) return null;
            ServiceLink l = new ServiceLink(c, screen);
            screen.linkToDeath(() -> {
                to.lost(l);
                l.held.close();
                connect(app, to);
            }, 0);
            link = l;
            return l;
        } finally {
            if (link == null) c.close();
        }
    }

    @Override public Sent send(ScreenCall call) {
        Parcel data = Parcel.obtain(), reply = Parcel.obtain();
        try {
            data.writeByteArray(call.encode());
            if (!screen.transact(CALL, data, reply, 0)) return Sent.REFUSED;
            reply.readException();
            return reply.readInt() == 1 ? Sent.DONE : Sent.REFUSED;
        } catch (RemoteException e) {
            return Sent.GONE;
        } catch (RuntimeException e) {   // what the service threw
            Log.w(TAG, call + " refused: " + e);
            return Sent.REFUSED;
        } finally {
            data.recycle();
            reply.recycle();
        }
    }
}
