#!/usr/bin/env python3
"""Hook (UserPromptSubmit): the between-turns half of the guard. Continuous polling during a long
turn is usage_guard.py (PostToolUse); this one fires when the user submits a prompt.

Same policy object, same three ideas (see usagelib.limit_signal):
  * plan limit with no credit cover, or a LOW CREDIT BALANCE → urgent: leave the project runnable
    and refresh the curated session summary NOW, while there is still room.
  * plan limit but usage credits are covering → not a cutoff. Say it once and carry on.
  * approaching-the-buffer / big-transcript / expensive-context → a nudge, never a stop.

Prints to stdout → the text is added to the turn's context. Does NOT act after compaction: the
whole point is to save while there is still context left to save from.
"""
import sys, os, json, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
try:
    from usagelib import (usage_snapshot, limit_signal, context_state, context_cost_step, bytes_since_compaction,
                          Verdict, USAGE_URGENT, CONTEXT_COST_WARN)
    LIB = True
except Exception:  # a broken/missing lib must never break the session
    LIB = False

BUFFER_BYTES = int(os.environ.get("CLAUDE_SESSION_BUFFER_BYTES", "400000"))
USAGE_THRESH = float(os.environ.get("CLAUDE_SESSION_USAGE_THRESHOLD", "90"))
THROTTLE_SEC = int(os.environ.get("CLAUDE_SESSION_REMIND_THROTTLE", "600"))

SAVE_NOW = (
    "Keep working; just keep the project runnable and "
    "write/refresh the curated docs/memory/sessions/session-NNN-YYYY-MM-DD.md (header block + "
    "running summary). The raw session-NNN-<ID>.json and rendered session-NNN-<ID>.md are kept "
    "fresh automatically; only the human summary needs you."
)


def throttled(sid, tag, seconds):
    """True when this tag already fired for this session inside the window."""
    path = f"/tmp/claude_sesslog_{tag}_{sid}.last"
    try:
        if os.path.exists(path) and time.time() - os.path.getmtime(path) < seconds:
            return True
        open(path, "w").close()
    except Exception:
        pass
    return False


def bracket_already_warned(sid, bracket):
    """One context-cost notice per growth bracket (see usagelib.context_cost_step)."""
    path = f"/tmp/claude_sesslog_ctxcost_{sid}.last"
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


def main():
    if not LIB:
        return 0
    try:
        data = json.load(sys.stdin)
    except Exception:
        return 0
    tp = data.get("transcript_path") or ""
    sid = data.get("session_id") or "unknown"
    size = bytes_since_compaction(tp)

    snap = usage_snapshot()
    signal = limit_signal(snap)
    ctx = context_state(tp)

    lines = []

    # ---------------------------------------------------------------- urgent (bypasses throttle)
    if signal.verdict is Verdict.STOP:
        lines.append(f"🛑 {signal.explanation} — near the limit. {SAVE_NOW}")

    # ------------------------------------------------- plan limit covered by credits: not a stop
    elif signal.verdict is Verdict.ON_CREDITS:
        if not throttled(sid, "credits", THROTTLE_SEC):
            lines.append(
                f"💳 {signal.explanation}. Not a cutoff — keep working; the guard will call time "
                "when the credit balance runs low. Say so to the user in one line so they can "
                "decide whether to pause."
            )

    # ------------------------------------------------- approaching the buffer, or a big transcript
    else:
        plan_near = (snap.plan_pct is not None and USAGE_THRESH <= snap.plan_pct < USAGE_URGENT
                     and not snap.credits_covering)
        if plan_near and not throttled(sid, "buffer", THROTTLE_SEC):
            lines.append(f"⚠️ {snap.plan_kind or 'plan'} limit at {snap.plan_pct:.0f}% "
                         f"(buffer reached). {SAVE_NOW}")
        # The byte size is only a fallback for when no reply has reported its token count.
        elif ctx.used is None and size >= BUFFER_BYTES and not throttled(sid, "bytes", THROTTLE_SEC):
            lines.append(f"⏳ Transcript ~{size // 1024} KB — a context compact may be near "
                         f"(byte-buffer). {SAVE_NOW}")

    # ---------------------------------------------------------------- context cost (never a stop)
    bracket = context_cost_step(ctx.used)
    if bracket is not None and not bracket_already_warned(sid, bracket):
        lines.append(
            f"📈 Context is ~{ctx.used // 1000}k tokens of a {ctx.window // 1000}k window. Past "
            f"~{CONTEXT_COST_WARN // 1000}k the whole conversation is resent every turn, so each "
            "turn costs noticeably more. Mention it to the user in one line so they can /compact "
            "or start a fresh session if they prefer not to pay for the backlog."
        )

    if lines:
        print(" ".join(lines))
    return 0


sys.exit(main())
