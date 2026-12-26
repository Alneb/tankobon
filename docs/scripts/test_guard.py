#!/usr/bin/env python3
"""Regression test for the session guard (usagelib / usage_guard / remind_session_log).

Covers: the live usage endpoint; parsing of the REAL payload shape; the policy edge cases the live
account cannot currently produce (credits off, credit cap nearly spent, spend limit reached, a bare
severity word); context-window detection; cost brackets; and both hooks end-to-end with piped stdin.

Run it from anywhere:  python3 test_guard.py
It tests the copy of the tooling sitting NEXT TO IT, so a project's mirrored copy checks itself."""
import sys, os, json, glob, subprocess

HOOKS = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HOOKS)
import usagelib as U

FAIL = []


def check(name, got, want):
    ok = got == want
    print(f"  {'PASS' if ok else 'FAIL'}  {name}: {got!r}" + ("" if ok else f"  (want {want!r})"))
    if not ok:
        FAIL.append(name)


print("=== 1. real endpoint → snapshot ===")
snap = U.usage_snapshot(cache_sec=0)
for f in snap.__dataclass_fields__:
    print(f"  {f:18} = {getattr(snap, f)!r}")
print(f"  credits_covering   = {snap.credits_covering}")
sig = U.limit_signal(snap)
print(f"  VERDICT: {sig.verdict.value} — {sig.explanation}")

print("\n=== 2. snapshot parsing from the REAL payload shape ===")
real = json.loads(r'''
{"five_hour":{"utilization":2.0,"resets_at":"2026-07-31T23:09:59Z","limit_dollars":null},
 "seven_day":{"utilization":40.0,"resets_at":"2026-08-04T09:59:59Z"},
 "extra_usage":{"is_enabled":true,"monthly_limit":null,"used_credits":2625.0,"utilization":null,
   "currency":"CAD","decimal_places":2,"disabled_reason":null,"user_disabled":false,
   "spend_limit_reached":false,"credits_ever_enabled":true},
 "limits":[{"kind":"session","group":"session","percent":2,"severity":"normal","is_active":false},
           {"kind":"weekly_all","group":"weekly","percent":40,"severity":"normal","is_active":true}],
 "spend":{"used":{"amount_minor":2625,"currency":"CAD","exponent":2},"limit":null,"percent":0,
   "severity":"normal","enabled":true,"cap":null,"balance":null}}''')


def snap_from(payload):
    """Parse a payload without touching the network or the cache."""
    orig = U.fetch_usage
    U.fetch_usage = lambda cache_sec=90: payload
    try:
        return U.usage_snapshot()
    finally:
        U.fetch_usage = orig


s = snap_from(real)
check("worst plan limit is the weekly 40%, not the 5-hour 2%", (s.plan_pct, s.plan_kind), (40.0, "weekly_all"))
check("minor units 2625 -> 26.25 major", s.credits_used, 26.25)
check("currency picked up", s.currency, "CAD")
check("no cap reported -> credits_pct is None (not a bogus 0%)", s.credits_pct, None)
check("no cap -> remaining unknown", s.credits_remaining, None)
check("credits are covering", s.credits_covering, True)
check("verdict OK at 40%", U.limit_signal(s).verdict, U.Verdict.OK)

print("\n=== 3. policy edge cases ===")


def variant(**over):
    p = json.loads(json.dumps(real))
    for path, val in over.items():
        parts = path.split(".")
        node = p
        for k in parts[:-1]:
            node = node[k]
        node[parts[-1]] = val
    return snap_from(p)


# plan limit hit, credits ON, no cap → keep working
s2 = variant(**{"limits": [{"kind": "session", "percent": 97, "severity": "warning", "is_active": True}]})
sig2 = U.limit_signal(s2)
check("97% + credits on, no cap -> ON_CREDITS", sig2.verdict, U.Verdict.ON_CREDITS)
print(f"        msg: {sig2.explanation}")

# plan limit hit, credits OFF → stop (the classic behaviour)
s3 = variant(**{"limits": [{"kind": "session", "percent": 97, "is_active": True}],
                "extra_usage.is_enabled": False, "spend.enabled": False})
sig3 = U.limit_signal(s3)
check("97% + credits off -> STOP", sig3.verdict, U.Verdict.STOP)
print(f"        msg: {sig3.explanation}")

# credits enabled but spend limit already reached → stop even below the plan limit
s4 = variant(**{"extra_usage.spend_limit_reached": True})
sig4 = U.limit_signal(s4)
check("spend limit reached -> STOP", sig4.verdict, U.Verdict.STOP)
print(f"        msg: {sig4.explanation}")

# credits with a cap, 92% spent → balance low → stop
s5 = variant(**{"limits": [{"kind": "session", "percent": 97, "is_active": True}],
                "spend.limit": {"amount_minor": 10000, "currency": "CAD", "exponent": 2},
                "spend.used": {"amount_minor": 9200, "currency": "CAD", "exponent": 2},
                "spend.percent": 92})
sig5 = U.limit_signal(s5)
check("credit cap 92% spent -> STOP", sig5.verdict, U.Verdict.STOP)
check("  remaining computed", round(s5.credits_remaining, 2), 8.0)
print(f"        msg: {sig5.explanation}")

# credits with a cap, 50% spent, plan limit hit → keep working, with numbers
s6 = variant(**{"limits": [{"kind": "session", "percent": 99, "is_active": True}],
                "spend.limit": {"amount_minor": 10000, "currency": "CAD", "exponent": 2},
                "spend.used": {"amount_minor": 5000, "currency": "CAD", "exponent": 2},
                "spend.percent": 50})
sig6 = U.limit_signal(s6)
check("credit cap 50% spent -> ON_CREDITS", sig6.verdict, U.Verdict.ON_CREDITS)
print(f"        msg: {sig6.explanation}")

# tiny remaining balance under the floor → stop even at a low percentage
s7 = variant(**{"spend.balance": {"amount_minor": 300, "currency": "CAD", "exponent": 2}})
check("balance 3.00 <= floor 5 -> STOP", U.limit_signal(s7).verdict, U.Verdict.STOP)

# the API's own severity word, with no numbers at all
s8 = variant(**{"spend.severity": "critical"})
check("severity 'critical' with no numbers -> STOP", U.limit_signal(s8).verdict, U.Verdict.STOP)

# failed fetch must NOT be read as all-clear nor as an alarm
s9 = snap_from(None)
check("fetch failure -> ok=False", s9.ok, False)
check("fetch failure -> quiet OK", U.limit_signal(s9).verdict, U.Verdict.OK)

print("\n=== 4. context window detection ===")
for model, want in [("claude-opus-5", 1000000), ("claude-opus-4-8", 1000000),
                    ("claude-sonnet-5", 200000), ("claude-sonnet-5[1m]", 1000000),
                    ("claude-haiku-4-5-20251001", 200000), ("claude-fable-5", 1000000),
                    ("some-unreleased-model", 1000000), ("", 1000000)]:
    check(f"window({model or '<empty>'})", U.context_window_for(model), want)

os.environ["CLAUDE_CONTEXT_WINDOW"] = "123456"
check("env override wins", U.context_window_for("claude-opus-5"), 123456)
del os.environ["CLAUDE_CONTEXT_WINDOW"]

print("\n=== 5. cost brackets (150k, then every 50k) ===")
for used, want in [(0, None), (149999, None), (150000, 150000), (183000, 150000),
                   (200000, 200000), (249999, 200000), (250000, 250000), (None, None)]:
    check(f"bracket({used})", U.context_cost_step(used), want)

print("\n=== 6. real transcript -> context state ===")
# Newest transcript from any instance — no hardcoded path, so this runs on any machine/account.
cands = []
for root in glob.glob(os.path.expanduser("~/.claude*")):
    cands += glob.glob(os.path.join(root, "**", "projects", "*", "*.jsonl"), recursive=True)
    cands += glob.glob(os.path.join(root, "projects", "*", "*.jsonl"))
tp = max(set(cands), key=os.path.getmtime) if cands else ""
print(f"  transcript: {os.path.basename(tp) or '(none found)'}")
st = U.context_state(tp)
print(f"  used={st.used} window={st.window} pct={st.pct} model={st.model}")
check("real transcript resolves a known window", st.window in (200000, 1000000), True)

print("\n=== 7. hooks end-to-end (real stdin payloads) ===")
payload = json.dumps({"transcript_path": tp, "cwd": os.getcwd(), "session_id": "TESTSID"})


def run(script, env=None):
    e = dict(os.environ)
    e.update(env or {})
    r = subprocess.run([sys.executable, os.path.join(HOOKS, script)],
                       input=payload, capture_output=True, text=True, env=e, timeout=30)
    return r


def text_of(r):
    """usage_guard emits a JSON envelope (emoji arrive \\u-escaped); remind_session_log emits
    plain text. Decode so assertions can look at what the model would actually read."""
    out = r.stdout.strip()
    if out.startswith("{"):
        try:
            return json.loads(out)["hookSpecificOutput"]["additionalContext"]
        except Exception:
            return out
    return out


for script in ("usage_guard.py", "remind_session_log.py"):
    r = run(script)
    print(f"  {script} rc={r.returncode} stderr={r.stderr.strip()[:200]!r}")
    print(f"    stdout: {r.stdout.strip()[:400] or '(silent — nothing to report)'}")
    if r.returncode != 0 or r.stderr.strip():
        FAIL.append(f"{script} clean run")

print("\n  -- forced: cost warning at a 1k threshold --")
for script in ("usage_guard.py", "remind_session_log.py"):
    r = run(script, {"CLAUDE_CONTEXT_COST_WARN": "1000", "CLAUDE_CONTEXT_COST_STEP": "1000"})
    txt = text_of(r)
    print(f"  {script}: {txt[:300] or '(silent)'}")
    check(f"{script} cost warning fires", "📈" in txt, True)

print("\n  -- cost warning is once per bracket (second call must be silent) --")
for script in ("usage_guard.py", "remind_session_log.py"):
    r = run(script, {"CLAUDE_CONTEXT_COST_WARN": "1000", "CLAUDE_CONTEXT_COST_STEP": "1000"})
    check(f"{script} second cost warning suppressed", "📈" in text_of(r), False)

print("\n  -- forced: plan limit at 1% threshold, credits covering --")
for script in ("usage_guard.py", "remind_session_log.py"):
    r = run(script, {"CLAUDE_SESSION_USAGE_URGENT": "1"})
    txt = text_of(r)
    print(f"  {script}: {txt[:300] or '(silent)'}")
    check(f"{script} on-credits notice fires", "💳" in txt, True)
    check(f"{script} on-credits is NOT a stop", "STOP now" in txt or "LIMIT IMMINENT" in txt, False)

print("\n=== 8. end-to-end STOP paths, via a SEEDED usage cache ===")
# The hooks read /tmp/claude_usage_5h_<account>.json before hitting the network, so seeding it
# exercises the real code path with a payload the live account does not currently produce.
CACHE = U._cache_path()
# cwd without docs/memory/ so the staleness guard cannot swallow the directive during the test.
scratch = os.path.dirname(os.path.abspath(__file__))
stop_payload = json.dumps({"transcript_path": tp, "cwd": scratch, "session_id": "TESTSID"})


def run_seeded(script, raw, env=None):
    with open(CACHE, "w") as f:
        json.dump({"pct": (raw.get("five_hour") or {}).get("utilization"), "raw": raw}, f)
    e = dict(os.environ)
    e.update(env or {})
    r = subprocess.run([sys.executable, os.path.join(HOOKS, script)],
                       input=stop_payload, capture_output=True, text=True, env=e, timeout=30)
    return text_of(r)


try:
    no_credits = json.loads(json.dumps(real))
    no_credits["limits"] = [{"kind": "session", "percent": 97, "is_active": True}]
    no_credits["extra_usage"]["is_enabled"] = False
    no_credits["spend"]["enabled"] = False
    for script in ("usage_guard.py", "remind_session_log.py"):
        txt = run_seeded(script, no_credits)
        print(f"  {script} (97%, credits OFF): {txt[:200]}")
        check(f"  {script} -> stop directive", "🛑" in txt, True)
        check(f"  {script} -> asks for the session log", "session-NNN" in txt, True)

    low_credit = json.loads(json.dumps(real))
    low_credit["limits"] = [{"kind": "session", "percent": 99, "is_active": True}]
    low_credit["spend"].update({"limit": {"amount_minor": 10000, "currency": "CAD", "exponent": 2},
                                "used": {"amount_minor": 9600, "currency": "CAD", "exponent": 2},
                                "percent": 96})
    for script in ("usage_guard.py", "remind_session_log.py"):
        txt = run_seeded(script, low_credit)
        print(f"  {script} (credits 96% spent): {txt[:200]}")
        check(f"  {script} -> stop on low balance", "🛑" in txt, True)
finally:
    # CRITICAL: never leave a fake payload in the shared cache — the live session reads it too.
    try:
        os.remove(CACHE)
    except OSError:
        pass
    print(f"  seeded cache removed: {not os.path.exists(CACHE)}")

print("\n" + ("ALL PASS" if not FAIL else f"FAILURES: {FAIL}"))
sys.exit(1 if FAIL else 0)
