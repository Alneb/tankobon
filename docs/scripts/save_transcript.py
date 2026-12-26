#!/usr/bin/env python3
# Hook (Stop / PreCompact / SessionEnd): copy this session's transcript JSON into the project's
# docs/memory/sessions/ and render a human-readable .md beside it, so the raw session is NEVER
# lost — it survives compaction and an abrupt session/usage-limit cutoff. Runs BEFORE compaction
# (PreCompact) and after every turn (Stop). Always non-fatal (exit 0), never blocks the session.
#
# Naming (matches CLAUDE.md):
#   curated summary (written by Claude): session-NNN-YYYY-MM-DD.md   ← we only READ these to learn NNN
#   raw transcript copy:                 session-NNN-<ID>.json
#   rendered transcript:                 session-NNN-<ID>.md
# Until a curated summary with this Session ID exists we don't know NNN, so we fall back to
# session-<ID>.json / .md and upgrade to the NNN- name once the summary appears.
import sys, os, json, re, glob, shutil, subprocess

HOOKS_DIR = os.path.dirname(os.path.abspath(__file__))
RENDER = os.path.join(HOOKS_DIR, "render_session.sh")
SUMMARY_RE = re.compile(r"^session-(\d+)(?:-\d{4}-\d{2}-\d{2})?\.md$")  # curated summary, optional date
# The full session-tooling set. The master lives in ~/.claude/hooks/ (settings.json points here);
# it is mirrored into every project's docs/ so each repo carries its own up-to-date copy.
SCRIPTS = ["save_transcript.py", "remind_session_log.py", "usage_guard.py", "usagelib.py",
           "log_notification.py", "render_session.sh",  # md2html.py retired: no HTML (the user, 2026-10-16)
           # test_guard.py imports usagelib from its OWN directory, so a mirrored copy tests the
           # mirrored tooling — each repo can verify the guard it actually carries.
           "test_guard.py"]


def sync_scripts(proj):
    """Scatter the tooling into <project>/docs/scripts/, refreshing any copy older than master."""
    docs = os.path.join(proj, "docs", "scripts")
    try:
        os.makedirs(docs, exist_ok=True)
    except Exception:
        return
    for name in SCRIPTS:
        src, dst = os.path.join(HOOKS_DIR, name), os.path.join(docs, name)
        if not os.path.exists(src):
            continue
        try:
            if not os.path.exists(dst) or os.path.getmtime(src) > os.path.getmtime(dst):
                shutil.copy2(src, dst)
                os.chmod(dst, 0o755)
        except Exception:
            pass


def find_project(cwd):
    d = cwd
    while True:
        if os.path.isdir(os.path.join(d, "docs", "memory")):
            return d
        p = os.path.dirname(d)
        if p == d:
            break
        d = p
    try:
        r = subprocess.run(["git", "-C", cwd, "rev-parse", "--show-toplevel"],
                           capture_output=True, text=True, timeout=5)
        if r.returncode == 0 and r.stdout.strip():
            return r.stdout.strip()
    except Exception:
        pass
    return cwd


def session_number(sessions_dir, sid):
    """NNN of the curated summary whose header carries this Session ID, else None."""
    if not sid:
        return None
    for p in glob.glob(os.path.join(sessions_dir, "session-*.md")):
        m = SUMMARY_RE.match(os.path.basename(p))
        if not m:
            continue
        try:
            with open(p, "r", errors="replace") as f:
                if sid in f.read(4000):
                    return m.group(1)
        except Exception:
            continue
    return None


def main():
    try:
        data = json.load(sys.stdin)
    except Exception:
        return 0
    tp = data.get("transcript_path") or ""
    cwd = data.get("cwd") or os.getcwd()
    sid = data.get("session_id") or "unknown"
    if not tp or not os.path.exists(tp):
        return 0
    proj = find_project(cwd)
    sync_scripts(proj)  # keep every project's docs/ copy of the tooling current
    sdir = os.path.join(proj, "docs", "memory", "sessions")
    try:
        os.makedirs(sdir, exist_ok=True)
    except Exception:
        return 0
    nnn = session_number(sdir, sid)
    base = f"session-{nnn}-{sid}" if nnn else f"session-{sid}"
    jpath = os.path.join(sdir, base + ".json")
    try:
        shutil.copy2(tp, jpath)
    except Exception:
        return 0
    # The renderer lives in each project's docs/ (like docs/update-history.sh); self-install
    # it from the master copy the first time, then always use the project's own.
    proj_render = os.path.join(proj, "docs", "scripts", "render_session.sh")
    if not os.path.exists(proj_render):
        try:
            os.makedirs(os.path.join(proj, "docs", "scripts"), exist_ok=True)
            shutil.copy2(RENDER, proj_render)
            os.chmod(proj_render, 0o755)
        except Exception:
            proj_render = RENDER
    try:
        subprocess.run(["bash", proj_render, jpath, os.path.join(sdir, base + ".md")],
                       capture_output=True, timeout=60)
    except Exception:
        pass
    # Once NNN is known, drop the pre-NNN fallback copies so the folder stays clean.
    if nnn:
        for ext in (".json", ".md"):
            old = os.path.join(sdir, f"session-{sid}{ext}")
            if os.path.exists(old):
                try:
                    os.remove(old)
                except Exception:
                    pass
    return 0


sys.exit(main())
