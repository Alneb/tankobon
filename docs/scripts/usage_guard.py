#!/usr/bin/env python3
"""Hook (PostToolUse): fires after EVERY tool call, so it POLLS as Claude works (no manual calls).

Three signals now, and only the first two are a "stop before it's too late":

  1. PLAN LIMIT (5-hour "session" / weekly, from the oauth usage endpoint)
       - no usage-credit cover  → >= USAGE_URGENT (95%) is a STOP: the session is about to be cut.
       - usage credits enabled  → NOT a stop. Credits are what the user bought them for: keep
         working until the CREDIT limit is reached, and only say once that billing has switched.
  2. CREDIT BALANCE LOW → the old 95% behaviour, moved to where the money now runs out: STOP,
     leave the code runnable, write the session log.
  3. CONTEXT COST (informational, never a stop) → past CONTEXT_COST_WARN (150k tokens) each turn
     re-sends the whole conversation, so it gets steadily more expensive. Tell the USER, once per
     50k bracket, so they can decide to /compact. This is deliberately absolute, not a percentage:
     on a 1M window 80% is 800k tokens, long past the point where the cost is worth mentioning.
  4. CONTEXT FULL >= CONTEXT_WARN (80%) → auto-compact imminent (it fires before 100%): STOP.

Urgent hits are staleness-guarded so they go quiet once the session summary is fresh (no loops);
notices are throttled by time / by cost bracket. Always non-fatal, always exit 0.
"""
import sys, os, json, glob, re, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
try:
    from usagelib import (usage_snapshot, limit_signal, context_state, context_cost_step,
                          Verdict, CONTEXT_WARN, CONTEXT_COST_WARN)
    LIB = True
except Exception:  # a broken/missing lib must never break the session
    LIB = False

STALE_SEC = int(os.environ.get("CLAUDE_SESSION_URGENT_STALE", "120"))
NOTICE_THROTTLE = int(os.environ.get("CLAUDE_SESSION_NOTICE_THROTTLE", "900"))
SUMMARY_RE = re.compile(r"^session-(\d+)(?:-\d{4}-\d{2}-\d{2})?\.md$")

WRAP_UP = (
    "Checkpoint, then KEEP WORKING: keep the code runnable (commit finished steps) and the session "
    "log current. Do NOT stop or wrap up because of this notice; the limit itself ends the session "
    "(the user, 2026-10-18: \"don't stop under any circumstance\")."
)


def find_project(cwd):
    d = cwd
    while True:
        if os.path.isdir(os.path.join(d, "docs", "memory")):
            return d
        p = os.path.dirname(d)
        if p == d:
            break
        d = p
    return cwd


def summary_fresh(cwd):
    """True if a curated summary was written in the last STALE_SEC — the urgent directive has just
    been obeyed, so repeating it would only spin the model in circles."""
    sdir = os.path.join(find_project(cwd), "docs", "memory", "sessions")
    newest = 0
    try:
        for p in glob.glob(os.path.join(sdir, "session-*.md")):
            if SUMMARY_RE.match(os.path.basename(p)):
                newest = max(newest, os.path.getmtime(p))
    except Exception:
        pass
    return bool(newest) and (time.time() - newest < STALE_SEC)


def fired_recently(tag, sid, throttle):
    """Time-throttle a non-urgent notice, per session and per tag. Returns True if it should be
    suppressed; stamps the sentinel otherwise."""
    path = f"/tmp/claude_guard_{tag}_{sid}.last"
    try:
        if os.path.exists(path) and time.time() - os.path.getmtime(path) < throttle:
            return True
        open(path, "w").close()
    except Exception:
        pass
    return False


def bracket_already_warned(sid, bracket):
    """Cost notices are throttled by GROWTH, not by clock: one warning per 50k-token bracket, so a
    long session hears about it again at 200k / 250k but is never nagged inside one bracket."""
    path = f"/tmp/claude_guard_ctxcost_{sid}.last"
    try:
        if os.path.exists(path):
            with open(path) as f:
                if int((f.read() or "0").strip() or 0) >= bracket:
                    return True
        with open(path, "w") as f:
            f.write(str(bracket))
    except Exception:
        pass
    return False


def emit(msg):
    print(json.dumps({"hookSpecificOutput": {"hookEventName": "PostToolUse",
                                             "additionalContext": msg}}))


def main():
    if not LIB:
        return 0
    try:
        data = json.load(sys.stdin)
    except Exception:
        return 0
    tp = data.get("transcript_path") or ""
    cwd = data.get("cwd") or os.getcwd()
    sid = data.get("session_id") or "unknown"

    snap = usage_snapshot()
    signal = limit_signal(snap)
    ctx = context_state(tp)

    ctx_full = ctx.pct is not None and ctx.pct >= CONTEXT_WARN

    # ---------------------------------------------------------------- urgent: stop and wrap up
    if signal.verdict is Verdict.STOP or ctx_full:
        if summary_fresh(cwd) or fired_recently("urgent", sid, NOTICE_THROTTLE):
            return 0
        reasons = []
        if signal.verdict is Verdict.STOP:
            reasons.append(signal.explanation)
        if ctx_full:
            reasons.append(f"CONTEXT ~{ctx.pct:.0f}% of {ctx.window // 1000}k full "
                           "(auto-compact imminent)")
        emit(f"🛑 {'; and '.join(reasons)} — near the limit. {WRAP_UP}")
        return 0

    # ---------------------------------------------------------------- notices (keep working)
    notes = []

    if signal.verdict is Verdict.ON_CREDITS and not fired_recently("credits", sid, NOTICE_THROTTLE):
        notes.append(
            f"💳 {signal.explanation}. This is NOT a stop — usage credits exist to be spent, so "
            "keep working; the guard will call time when the credit balance actually runs low. "
            "Tell the user plainly, in one line, that the plan limit is reached and further work "
            "is billing usage credits, so they can decide whether to pause."
        )

    bracket = context_cost_step(ctx.used)
    if bracket is not None and not bracket_already_warned(sid, bracket):
        notes.append(
            f"📈 Context is ~{ctx.used // 1000}k tokens of a {ctx.window // 1000}k window. Past "
            f"~{CONTEXT_COST_WARN // 1000}k the whole conversation is resent every turn, so each "
            "turn costs noticeably more. Not urgent and nothing to stop for — but mention it to "
            "the user in one line so they can choose to /compact (or start a fresh session) if "
            "they would rather not pay for the backlog."
        )

    if notes:
        emit(" ".join(notes))
    return 0


sys.exit(main())
