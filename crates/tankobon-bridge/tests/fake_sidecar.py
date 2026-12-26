"""A stand-in for the JVM sidecar, for the bridge tests: speaks the same JSON lines."""
import json, sys, threading, time

out_lock = threading.Lock()
def reply(obj):
    with out_lock:
        sys.stdout.write(json.dumps(obj) + "\n"); sys.stdout.flush()

answers, calls = {}, [0]
def host(method, params):
    """Asks the server (as QuickJs does) and waits for its answer."""
    with out_lock:
        calls[0] += 1; n = calls[0]
        ev = threading.Event(); answers[n] = ev
        sys.stdout.write(json.dumps({"call": n, "method": method, "params": params}) + "\n"); sys.stdout.flush()
    ev.wait(10)
    return ev.value

def handle(req):
    m, p, i = req["method"], req.get("params") or {}, req["id"]
    if m == "echo":
        reply({"id": i, "result": p})
    elif m == "slow":
        time.sleep(p["s"]); reply({"id": i, "result": p["s"]})
    elif m == "fail":
        reply({"id": i, "error": {"kind": "network", "message": "HTTP 503"}})
    elif m == "noise":
        print("an extension's stray println", flush=True); reply({"id": i, "result": "ok"})
    elif m == "crash":
        sys.stdout.flush(); import os; os._exit(3)
    elif m == "js":
        c = host("js.create", {})["result"]["context"]
        r = host("js.eval", {"context": c, "script": p["script"]})
        host("js.close", {"context": c})
        reply({"id": i, "result": r})
    elif m == "cancel":
        pass

for line in sys.stdin:
    msg = json.loads(line)
    if "answer" in msg:
        ev = answers.pop(msg["answer"]); ev.value = msg; ev.set()
        continue
    threading.Thread(target=handle, args=(msg,), daemon=True).start()
