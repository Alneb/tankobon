package app.cash.quickjs;

// The QuickJs API extensions use (Mihon ships QuickJS on Android). The scripts run in real QuickJS in the tankobon
// server, reached over the sidecar's wire (tankobon.bridge.Host), so the sidecar needs no JavaScript engine.
// Values come back as on Android: Boolean, Integer, Long, Double, String, arrays of those, or null.
// `set` (exposing a Java object to the script) cannot cross a process boundary and throws.

import java.io.Closeable;
import java.nio.charset.StandardCharsets;
import kotlinx.serialization.json.JsonArray;
import kotlinx.serialization.json.JsonElement;
import kotlinx.serialization.json.JsonElementKt;
import kotlinx.serialization.json.JsonNull;
import kotlinx.serialization.json.JsonObject;
import kotlinx.serialization.json.JsonPrimitive;
import tankobon.bridge.Host;

import java.util.HashMap;
import java.util.Map;

public final class QuickJs implements Closeable {
    private long context;

    public static QuickJs create() {
        return new QuickJs();
    }

    public QuickJs() {
        try {
            JsonElement r = Host.call("js.create", new JsonObject(new HashMap<>()));
            this.context = Long.parseLong(((JsonPrimitive) ((JsonObject) r).get("context")).getContent());
        } catch (RuntimeException e) {
            throw new QuickJsException(e.getMessage(), e);
        }
    }

    public Object evaluate(String script, String ignoredFileName) {
        return this.evaluate(script);
    }

    public Object evaluate(String script) {
        if (context == 0) throw new IllegalStateException("QuickJs is closed");
        Map<String, JsonElement> p = new HashMap<>();
        p.put("context", JsonElementKt.JsonPrimitive(context));
        p.put("script", JsonElementKt.JsonPrimitive(script));
        try {
            JsonElement r = Host.call("js.eval", new JsonObject(p));
            return translate(((JsonObject) r).get("value"));
        } catch (RuntimeException e) {
            throw new QuickJsException(e.getMessage(), e);
        }
    }

    private static Object translate(JsonElement v) {
        if (v == null || v instanceof JsonNull) return null;
        if (v instanceof JsonPrimitive p) {
            if (p.isString()) return p.getContent();
            String c = p.getContent();
            if (c.equals("true") || c.equals("false")) return Boolean.valueOf(c);
            if (!c.contains(".") && !c.contains("e") && !c.contains("E")) {
                long l = Long.parseLong(c);
                if (l >= Integer.MIN_VALUE && l <= Integer.MAX_VALUE) return (int) l;
                return l;
            }
            return Double.parseDouble(c);
        }
        if (v instanceof JsonArray a) {
            int n = a.size();
            if (n == 0) return new int[0];
            Object first = translate(a.get(0));
            if (first instanceof Boolean) {
                boolean[] out = new boolean[n];
                for (int i = 0; i < n; i++) out[i] = Boolean.TRUE.equals(translate(a.get(i)));
                return out;
            }
            if (first instanceof Integer || first instanceof Long || first instanceof Double) {
                boolean ints = true, longs = true;
                Object[] all = new Object[n];
                for (int i = 0; i < n; i++) {
                    all[i] = translate(a.get(i));
                    ints &= all[i] instanceof Integer;
                    longs &= all[i] instanceof Integer || all[i] instanceof Long;
                }
                if (ints) {
                    int[] out = new int[n];
                    for (int i = 0; i < n; i++) out[i] = (Integer) all[i];
                    return out;
                }
                if (longs) {
                    long[] out = new long[n];
                    for (int i = 0; i < n; i++) out[i] = ((Number) all[i]).longValue();
                    return out;
                }
                double[] out = new double[n];
                for (int i = 0; i < n; i++) out[i] = all[i] instanceof Number x ? x.doubleValue() : Double.NaN;
                return out;
            }
            if (first instanceof String) {
                String[] out = new String[n];
                for (int i = 0; i < n; i++) out[i] = translate(a.get(i)) instanceof String s ? s : null;
                return out;
            }
            Object[] out = new Object[n];
            for (int i = 0; i < n; i++) out[i] = translate(a.get(i));
            return out;
        }
        return null;
    }

    public byte[] compile(String sourceCode, String ignoredFileName) {
        return sourceCode.getBytes(StandardCharsets.UTF_8);
    }

    public Object execute(byte[] bytecode) {
        return this.evaluate(new String(bytecode, StandardCharsets.UTF_8));
    }

    public <T> void set(String name, Class<T> ignoredType, T object) {
        throw new UnsupportedOperationException("QuickJs.set: exposing Java objects to scripts is not supported");
    }

    @Override
    public void close() {
        if (context != 0) {
            Map<String, JsonElement> p = new HashMap<>();
            p.put("context", JsonElementKt.JsonPrimitive(context));
            try {
                Host.call("js.close", new JsonObject(p));
            } catch (RuntimeException ignored) {
                // The server drops every context when the sidecar goes anyway.
            }
            context = 0;
        }
    }
}
