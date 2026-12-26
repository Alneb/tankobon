#!/usr/bin/env python3
# Hook (Notification): append every notification payload Claude Code emits to a log, so we can
# discover EMPIRICALLY whether the usage/session-limit ("~95%") warning is delivered to hooks at
# all (its documented triggers are permission-needed + idle). If the limit warning ever shows up
# here, we can wire the session-log save to trigger on it. Always non-fatal.
import sys, os, json, datetime

LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "notifications.log")


def main():
    raw = sys.stdin.read()
    try:
        data = json.loads(raw)
    except Exception:
        data = {"_unparsed": raw}
    line = json.dumps({"at": datetime.datetime.now().isoformat(timespec="seconds"),
                       "payload": data}, ensure_ascii=False)
    try:
        with open(LOG, "a") as f:
            f.write(line + "\n")
    except Exception:
        pass
    return 0


sys.exit(main())
