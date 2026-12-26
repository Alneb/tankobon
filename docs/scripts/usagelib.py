#!/usr/bin/env python3
"""Shared helper for the session-guard hooks: read the OAuth token Claude Code already stores,
live-fetch account usage from https://api.anthropic.com/api/oauth/usage (the same source
`claude-acc usage` uses), and turn the raw JSON into ONE typed decision both hooks consume.

The token is read at runtime and is NEVER returned, printed, or embedded (these scripts get
scattered into repos and committed). The usage JSON is cached ~90 s since it is account-wide.

Design rules this file follows (CLAUDE.md):
  * ONE decision function (`limit_signal`) — usage_guard.py (PostToolUse) and
    remind_session_log.py (UserPromptSubmit) must never grow drifting copies of the policy.
  * Invalid states unrepresentable: the verdict is an enum, not a pile of booleans, and every
    signal carries a MANDATORY human explanation field, so a new branch cannot ship silent.
  * Shape-based, not hardcoded: the plan limits are read by iterating `limits[]`, so a new limit
    kind the API adds later (weekly_opus, whatever) is picked up without a code change.
"""
import os, json, glob, time, urllib.request
from dataclasses import dataclass
from enum import Enum
from typing import Optional

# ---------------------------------------------------------------- tunables (env-overridable)
# Plan limit (5-hour "session" / weekly): at or above this %, the session is about to be cut.
USAGE_URGENT = float(os.environ.get("CLAUDE_SESSION_USAGE_URGENT", "95"))
# Usage credits: % of the credit cap consumed that counts as "balance low".
CREDIT_URGENT = float(os.environ.get("CLAUDE_SESSION_CREDIT_URGENT", "90"))
# Usage credits: remaining balance (major units, e.g. CAD) that counts as "balance low" when the
# API reports an absolute remaining/balance instead of (or as well as) a percentage.
CREDIT_FLOOR = float(os.environ.get("CLAUDE_SESSION_CREDIT_FLOOR", "5"))
# Weekly limits are NOT a stop (the user, 2026-10-14: "ignore the weekly limit … this should be
# written in the hook"): only the 5-hour session limit and the credit balance stop work.
# CLAUDE_SESSION_WEEKLY_STOP=1 brings the weekly limits back into the stop rule.
WEEKLY_STOPS = os.environ.get("CLAUDE_SESSION_WEEKLY_STOP", "") == "1"


def _is_weekly(kind) -> bool:
    """A weekly limit by its name ("weekly_all", "weekly_opus", the legacy "seven_day", …)."""
    k = str(kind or "").lower()
    return "week" in k or "seven_day" in k

# Context window: % full at which auto-compact is imminent (it fires before 100%).
CONTEXT_WARN = float(os.environ.get("CLAUDE_SESSION_CONTEXT_WARN", "80"))
# Context window: ABSOLUTE token count from which every further turn is expensive. On a 1M window
# 80% is 800k — far past the point where the user may prefer to compact — so cost is warned in
# tokens, not in percent. Re-warned every CONTEXT_COST_STEP tokens of further growth.
CONTEXT_COST_WARN = int(os.environ.get("CLAUDE_CONTEXT_COST_WARN", "150000"))
CONTEXT_COST_STEP = int(os.environ.get("CLAUDE_CONTEXT_COST_STEP", "50000"))

# Model families that really do run a small window. Everything else is assumed large (1M) —
# see `context_window_for()` for why the default is the big one.
SMALL_WINDOW_HINTS = ("haiku",)
LARGE_WINDOW_HINTS = ("[1m]", "opus", "fable", "mythos")
SMALL_WINDOW = 200000
LARGE_WINDOW = 1000000


# ---------------------------------------------------------------- credentials / raw fetch
def creds_path():
    """Locate the ACTIVE account's .credentials.json. $CLAUDE_CONFIG_DIR is authoritative (the
    switch instances set it); with it UNSET this hook is running under the DEFAULT instance, so
    ~/.claude must win — preferring the claude-switch glob here made the default instance report
    the OTHER account's usage (false '96% limit imminent' while the real session sat <50%)."""
    ccd = os.environ.get("CLAUDE_CONFIG_DIR")
    cands = []
    if ccd:
        cands.append(os.path.join(ccd, ".credentials.json"))
    cands.append(os.path.expanduser("~/.claude/.credentials.json"))
    cands += sorted(glob.glob(os.path.expanduser("~/.claude-switch/**/.credentials.json"), recursive=True))
    for c in cands:
        if c and os.path.exists(c):
            return c
    return None


def _cache_path():
    """Per-ACCOUNT cache file. A single shared cache let one instance's usage number leak into
    the other's guard (cross-account contamination — the second half of the false-alarm bug)."""
    cp = creds_path() or "none"
    tag = "".join(ch if ch.isalnum() else "_" for ch in cp)[-60:]
    return f"/tmp/claude_usage_5h_{tag}.json"


# Kept as a module attr for back-compat with older mirrored callers; resolved per-account at call time.
CACHE = _cache_path()


def fetch_usage(cache_sec=90):
    """Raw usage JSON (dict) or None on any failure. Cached ~cache_sec per account.

    The WHOLE payload is cached now (older versions cached only the 5-hour %), because the credit
    balance and the per-limit severities live in sibling keys and re-fetching them separately would
    triple the request rate of a hook that fires after every single tool call."""
    cache = _cache_path()
    try:
        if os.path.exists(cache) and time.time() - os.path.getmtime(cache) < cache_sec:
            with open(cache) as f:
                blob = json.load(f)
            if isinstance(blob, dict) and "raw" in blob:
                return blob["raw"]
    except Exception:
        pass
    cp = creds_path()
    if not cp:
        return None
    try:
        with open(cp) as f:
            tok = (json.load(f).get("claudeAiOauth") or {}).get("accessToken")
        if not tok:
            return None
        req = urllib.request.Request(
            "https://api.anthropic.com/api/oauth/usage",
            headers={"Authorization": f"Bearer {tok}", "anthropic-beta": "oauth-2025-04-20",
                     "Accept": "application/json", "User-Agent": "claude-session-log-hook"})
        with urllib.request.urlopen(req, timeout=8) as r:
            data = json.loads(r.read().decode("utf-8", "replace"))
        if not isinstance(data, dict):
            return None
        try:
            with open(cache, "w") as f:
                # "pct" stays for older mirrored copies that read the legacy cache format.
                json.dump({"pct": (data.get("five_hour") or {}).get("utilization"), "raw": data}, f)
        except Exception:
            pass
        return data
    except Exception:
        return None


# ---------------------------------------------------------------- typed snapshot
@dataclass(frozen=True)
class UsageSnapshot:
    """One immutable read of the account's usage. Every field is Optional on purpose: the endpoint
    leaves most money fields null unless the account has a cap configured, and a hook that guessed
    a number there would invent a limit that does not exist."""
    plan_pct: Optional[float]        # worst ACTIVE plan limit, % consumed
    plan_kind: Optional[str]         # which limit that was ("session", "weekly_all", ...)
    plan_resets_at: Optional[str]    # ISO timestamp that limit rolls over, when reported
    five_hour_pct: Optional[float]   # the classic 5-hour number, kept for message text
    credits_enabled: bool            # extra usage is on AND still usable
    credits_exhausted: bool          # spend limit reached / turned off by the account
    credits_pct: Optional[float]     # % of the credit cap consumed (None = no cap reported)
    credits_used: Optional[float]    # spent so far, MAJOR units (e.g. 26.25)
    credits_remaining: Optional[float]  # left, MAJOR units, when the API reports a cap/balance
    currency: Optional[str]
    severity: Optional[str]          # the API's own word for the spend state ("normal"/"warning"/…)
    ok: bool                         # False when the fetch failed — never treat as "all clear"

    @property
    def credits_covering(self) -> bool:
        """True when going past the plan limit keeps working instead of cutting the session."""
        return self.credits_enabled and not self.credits_exhausted


def _money(value, fallback_exponent=2):
    """Money in these payloads comes either as {'amount_minor', 'exponent', 'currency'} or as a
    bare number in MINOR units (`extra_usage.used_credits` is 2625.0 for 26.25 CAD). Return
    (major_amount, currency) so callers never have to care which shape arrived."""
    if value is None:
        return (None, None)
    if isinstance(value, dict):
        minor = value.get("amount_minor")
        if minor is None:
            return (None, value.get("currency"))
        exp = value.get("exponent")
        exp = fallback_exponent if exp is None else int(exp)
        return (float(minor) / (10 ** exp), value.get("currency"))
    try:
        return (float(value) / (10 ** int(fallback_exponent)), None)
    except Exception:
        return (None, None)


def _worst_plan_limit(data):
    """Highest percentage among the plan limits, read SHAPE-BASED from `limits[]` so a limit kind
    the API adds later is covered without touching this file. Falls back to the legacy
    five_hour/seven_day blocks when `limits[]` is absent.

    Inactive limits still count: `is_active` marks which one the UI is currently showing, but a
    session limit sitting at 99% cuts the session whether or not it is the highlighted one."""
    best_pct, best_kind, best_reset = None, None, None
    for lim in (data.get("limits") or []):
        if not isinstance(lim, dict):
            continue
        pct = lim.get("percent")
        if pct is None:
            continue
        try:
            pct = float(pct)
        except Exception:
            continue
        kind = lim.get("kind") or lim.get("group")
        if _is_weekly(kind) and not WEEKLY_STOPS:
            continue  # never a stop (see WEEKLY_STOPS)
        if best_pct is None or pct > best_pct:
            best_pct, best_kind, best_reset = pct, kind, lim.get("resets_at")
    if best_pct is None:
        for key in ("five_hour",) + (("seven_day",) if WEEKLY_STOPS else ()):
            blk = data.get(key) or {}
            pct = blk.get("utilization")
            if pct is None:
                continue
            pct = float(pct)
            if best_pct is None or pct > best_pct:
                best_pct, best_kind, best_reset = pct, key, blk.get("resets_at")
    return best_pct, best_kind, best_reset


def usage_snapshot(cache_sec=90) -> UsageSnapshot:
    """Fetch + normalise. Never raises; a failed fetch returns ok=False with empty fields."""
    data = fetch_usage(cache_sec)
    if not data:
        return UsageSnapshot(None, None, None, None, False, False, None, None, None, None, None, False)

    plan_pct, plan_kind, plan_reset = _worst_plan_limit(data)
    five = (data.get("five_hour") or {}).get("utilization")

    extra = data.get("extra_usage") or {}
    spend = data.get("spend") or {}
    decimals = extra.get("decimal_places", 2)

    enabled = bool(extra.get("is_enabled") or spend.get("enabled"))
    exhausted = bool(extra.get("spend_limit_reached")
                     or extra.get("user_disabled")
                     or extra.get("disabled_reason")
                     or spend.get("disabled_reason"))

    used, cur = _money(spend.get("used"), decimals)
    if used is None:
        used, cur2 = _money(extra.get("used_credits"), decimals)
        cur = cur or cur2
    cur = cur or extra.get("currency")

    # A cap can be reported in any of three places depending on how the account is configured.
    cap = None
    for cand in (spend.get("limit"), spend.get("cap"), extra.get("monthly_limit")):
        cap, cap_cur = _money(cand, decimals)
        if cap is not None:
            cur = cur or cap_cur
            break
    balance, bal_cur = _money(spend.get("balance"), decimals)
    cur = cur or bal_cur

    pct = spend.get("percent")
    if pct is None:
        pct = extra.get("utilization")
    if pct is None and cap:
        pct = (used or 0.0) / cap * 100
    # `percent: 0` with NO cap configured is not "0% of something" — it is "nothing to be a % of".
    if pct is not None and cap is None and balance is None and not extra.get("monthly_limit"):
        pct = None

    remaining = balance
    if remaining is None and cap is not None:
        remaining = max(cap - (used or 0.0), 0.0)

    return UsageSnapshot(
        plan_pct=plan_pct, plan_kind=plan_kind, plan_resets_at=plan_reset,
        five_hour_pct=(float(five) if five is not None else None),
        credits_enabled=enabled, credits_exhausted=exhausted,
        credits_pct=(float(pct) if pct is not None else None),
        credits_used=used, credits_remaining=remaining, currency=cur,
        severity=(spend.get("severity") or extra.get("severity")), ok=True)


def five_hour_util(cache_sec=90):
    """Back-compat shim: 5-hour window utilization % (the 'session' limit), or None."""
    data = fetch_usage(cache_sec)
    if not data:
        return None
    return (data.get("five_hour") or {}).get("utilization")


# ---------------------------------------------------------------- the shared decision
class Verdict(Enum):
    """What the account state means for the session. Ordered least → most urgent."""
    OK = "ok"                  # nothing to say
    ON_CREDITS = "on_credits"  # plan limit reached, usage credits are covering → KEEP WORKING
    STOP = "stop"              # session about to be cut (no credit cover, or balance low)


@dataclass(frozen=True)
class Signal:
    """A guard decision. `explanation` is mandatory — a branch that forgets to say WHY it fired
    fails at construction, not silently in production (CLAUDE.md: make bugs impossible to write)."""
    verdict: Verdict
    explanation: str

    def __post_init__(self):
        if not self.explanation.strip():
            raise ValueError("Signal.explanation must say why the guard fired")


def _fmt_money(amount, currency):
    if amount is None:
        return "unknown"
    return f"{amount:,.2f}" + (f" {currency}" if currency else "")


def limit_signal(snap: UsageSnapshot,
                 usage_urgent: float = USAGE_URGENT,
                 credit_urgent: float = CREDIT_URGENT,
                 credit_floor: float = CREDIT_FLOOR) -> Signal:
    """THE policy, in one place, consumed by both hooks.

    Rules, in the user's words: stop at the plan limit ONLY if nothing covers it; if usage credits
    are on, keep working until the credit limit is reached; and when the credit balance runs low,
    do exactly what we used to do at 95% of the plan limit — stop and write the session log."""
    if not snap.ok:
        return Signal(Verdict.OK, "usage fetch failed — staying quiet rather than crying wolf")

    plan_hit = snap.plan_pct is not None and snap.plan_pct >= usage_urgent

    # --- credit balance low: the STOP condition moves here once credits are what's paying.
    credits_low = False
    why_low = ""
    if snap.credits_enabled:
        if snap.credits_exhausted:
            credits_low, why_low = True, "usage credits are exhausted or switched off"
        elif snap.credits_pct is not None and snap.credits_pct >= credit_urgent:
            credits_low, why_low = True, f"usage credits {snap.credits_pct:.0f}% spent"
        elif snap.credits_remaining is not None and snap.credits_remaining <= credit_floor:
            credits_low, why_low = True, (
                f"only {_fmt_money(snap.credits_remaining, snap.currency)} of usage credit left")
        elif str(snap.severity or "").lower() in ("warning", "critical", "exhausted", "low"):
            # Shape-based safety net: trust the API's own word even when it reports no numbers.
            credits_low, why_low = True, f"the API reports credit severity '{snap.severity}'"

    if credits_low:
        return Signal(Verdict.STOP, why_low)

    if plan_hit and snap.credits_covering:
        spent = _fmt_money(snap.credits_used, snap.currency)
        if snap.credits_pct is not None:
            cover = f"credits {snap.credits_pct:.0f}% used ({spent} spent)"
        elif snap.credits_remaining is not None:
            cover = f"{_fmt_money(snap.credits_remaining, snap.currency)} of credit left ({spent} spent)"
        else:
            cover = f"{spent} spent so far; the API reports NO credit cap, so the ceiling is unknown"
        return Signal(Verdict.ON_CREDITS,
                      f"{snap.plan_kind or 'plan'} limit at {snap.plan_pct:.0f}% — "
                      f"work now bills USAGE CREDITS: {cover}")

    if plan_hit:
        return Signal(Verdict.STOP,
                      f"{snap.plan_kind or 'plan'} limit at {snap.plan_pct:.0f}% "
                      "with no usage-credit cover")

    return Signal(Verdict.OK, "under every limit")


# ---------------------------------------------------------------- context window
@dataclass(frozen=True)
class ContextState:
    used: Optional[int]
    window: Optional[int]
    pct: Optional[float]
    model: Optional[str]


def context_window_for(model: str) -> int:
    """Context window for a model id.

    $CLAUDE_CONTEXT_WINDOW overrides everything. Otherwise the default is the LARGE (1M) window
    and only known-small families are narrowed — the inverse of the old table. Reason: every
    current model here (claude-opus-5, and anything tagged [1m]) runs 1M, and guessing 200k for an
    unrecognised id produced false 'context ~97%, compact imminent' alarms at ~170k real tokens.
    Guessing large is now the safe direction too, because the absolute 150k cost warning below
    fires regardless of the window — a genuinely-200k model still gets flagged at 75% full."""
    env_win = os.environ.get("CLAUDE_CONTEXT_WINDOW", "")
    if env_win.isdigit():
        return int(env_win)
    m = (model or "").lower()
    if any(h in m for h in LARGE_WINDOW_HINTS):
        return LARGE_WINDOW
    if any(h in m for h in SMALL_WINDOW_HINTS):
        return SMALL_WINDOW
    if "sonnet" in m:
        # Sonnet is 200k unless it carries the [1m] tag, which LARGE_WINDOW_HINTS already caught.
        return SMALL_WINDOW
    return LARGE_WINDOW


# The line Claude Code writes into the transcript where a compaction happened.
COMPACT_MARK = '"subtype":"compact_boundary"'


def bytes_since_compaction(transcript_path) -> int:
    """The transcript's size after its last compaction marker (the whole file when there is none):
    what the byte fallback should weigh — the file keeps every compacted turn, the context does not."""
    if not transcript_path or not os.path.exists(transcript_path):
        return 0
    try:
        with open(transcript_path, "rb") as f:
            data = f.read()
    except Exception:
        return 0
    cut = data.rfind(COMPACT_MARK.encode())
    return len(data) - (cut if cut >= 0 else 0)


def context_state(transcript_path) -> ContextState:
    """Estimate CONTEXT-window fullness (distinct from the usage limit) from the newest MAIN-CHAIN
    assistant message's token usage. Reads only the tail of the file so it stays cheap on every
    tool call.

    Sub-agent (`isSidechain`) messages are skipped: a Task agent runs its own separate context, so
    a Haiku sub-agent's 30k reading as 'the session' is wrong in both directions."""
    if not transcript_path or not os.path.exists(transcript_path):
        return ContextState(None, None, None, None)
    try:
        with open(transcript_path, "rb") as f:
            f.seek(0, 2)
            size = f.tell()
            f.seek(max(0, size - 300000))
            tail = f.read().decode("utf-8", "replace")
    except Exception:
        return ContextState(None, None, None, None)
    for ln in reversed(tail.splitlines()):
        # A compaction marker newer than any reply: the replies before it measured the conversation
        # that was compacted away (a 310k reading right after compacting to 90k). Unknown until the
        # next reply reports the real size.
        if COMPACT_MARK in ln:
            return ContextState(None, None, None, None)
        if '"usage"' not in ln or '"assistant"' not in ln:
            continue
        try:
            e = json.loads(ln)
        except Exception:
            continue
        if e.get("isSidechain"):
            continue
        msg = e.get("message") or {}
        u = msg.get("usage") or {}
        if not u:
            continue
        used = ((u.get("input_tokens") or 0) + (u.get("cache_read_input_tokens") or 0)
                + (u.get("cache_creation_input_tokens") or 0) + (u.get("output_tokens") or 0))
        model = msg.get("model") or ""
        window = context_window_for(model)
        pct = round(used / window * 100, 1) if window else None
        return ContextState(used, window, pct, model)
    return ContextState(None, None, None, None)


def context_fill(transcript_path):
    """Back-compat shim for older mirrored copies: (used_tokens, window, pct)."""
    st = context_state(transcript_path)
    return (st.used, st.window, st.pct)


def context_cost_step(used: Optional[int],
                      warn_at: int = CONTEXT_COST_WARN,
                      step: int = CONTEXT_COST_STEP) -> Optional[int]:
    """Which cost bracket the conversation has reached, or None below the first threshold.

    Returns the bracket floor (150000, 200000, 250000 …) so a caller can re-warn once per bracket
    instead of on every single tool call."""
    if used is None or used < warn_at or step <= 0:
        return None
    return warn_at + ((used - warn_at) // step) * step
