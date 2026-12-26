#!/usr/bin/env bash
# render_session.sh — turn a Claude Code session transcript (.jsonl/.json) into a clean,
# human-readable Markdown document. Usage: render_session.sh <transcript> <out.md>
#
# The output is designed to be good on TWO surfaces:
#   1. read as plain Markdown (GitHub / an editor) — headers, code fences, <details>;
#   2. (formerly fed to md2html.py; HTML conversion is retired, the user 2026-10-16) — the per-message <!--msg …--> markers
#      below stay as invisible HTML comments in the Markdown.
# The markers are HTML comments, so they are invisible when the file is read as plain md.
#
# Design choices vs. the first version:
#   - Long payloads are NO LONGER hard-truncated to 4 KB; anything over SOFT bytes is folded
#     into a <details> so the file stays readable but loses nothing up to HARD (a sanity cap
#     for pathological multi-megabyte blobs).
#   - tool_result turns (which arrive with role "user") are classified kind="tool" so the
#     HTML renderer styles them as tool output, not as something the human typed.
#   - Slash-command noise (<local-command-caveat>, <command-*>) is compacted to one line.
#   - A metadata header records event/message counts, the time span and the model(s) used.
set -uo pipefail
IN="${1:-}"; OUT="${2:-}"
[ -n "$IN" ] && [ -n "$OUT" ] || { echo "usage: render_session.sh <transcript> <out.md>" >&2; exit 2; }
[ -f "$IN" ] || { echo "render_session.sh: no such file: $IN" >&2; exit 1; }
python3 - "$IN" "$OUT" <<'PY'
import sys, json, re, html, os, base64

src, dst = sys.argv[1], sys.argv[2]
SOFT = 1600     # bytes over which a payload is folded into <details>
HARD = 200_000  # absolute sanity cap for a single pathological blob

# ── image extraction ─────────────────────────────────────────────────────────
# Any base64 image carried in the transcript (pasted by the user, or returned by a Read of a
# picture) is decoded once into an `assets/` cache folder beside the output .md and referenced
# with a normal Markdown image, so the HTML shows the real picture instead of a "[image]" note.
OUTDIR = os.path.dirname(os.path.abspath(dst))
ABASE = os.path.splitext(os.path.basename(dst))[0]
ASSETS = os.path.join(OUTDIR, "assets")
_EXT = {"image/png": "png", "image/jpeg": "jpg", "image/jpg": "jpg",
        "image/gif": "gif", "image/webp": "webp", "image/svg+xml": "svg"}
_img_n = [0]

def save_image(source):
    """Decode one image block into assets/ and return its Markdown-relative path (or None)."""
    if not isinstance(source, dict):
        return None
    if source.get("type") == "base64" and source.get("data"):
        ext = _EXT.get(source.get("media_type", ""), "png")
        try:
            raw = base64.b64decode(source["data"])
        except Exception:
            return None
        try:
            os.makedirs(ASSETS, exist_ok=True)
            _img_n[0] += 1
            fn = f"{ABASE}-img{_img_n[0]:03d}.{ext}"
            with open(os.path.join(ASSETS, fn), "wb") as f:
                f.write(raw)
            return f"assets/{fn}"
        except Exception:
            return None
    if source.get("type") == "url" and source.get("url"):
        return source["url"]
    return None

def as_text(s):
    """Coerce anything to a string; pretty-print dict/list as JSON."""
    if isinstance(s, str):
        return s
    try:
        return json.dumps(s, ensure_ascii=False, indent=2)
    except Exception:
        return str(s)

def hard_cap(s):
    if len(s) > HARD:
        return s[:HARD] + f"\n… (hard-capped, {len(s)-HARD} more chars dropped)"
    return s

def fold(body, lang="", summary=None):
    """Render `body` as a fenced code block, folding into <details> when it is long.
    `summary` is the closed-state label (defaults to a size hint)."""
    body = hard_cap(as_text(body))
    fence = f"```{lang}\n{body}\n```"
    if len(body) <= SOFT and body.count("\n") <= 24:
        return fence
    label = summary or f"show {len(body):,} chars / {body.count(chr(10)) + 1} lines"
    # A blank line around the fence is required so Markdown parses it inside <details>.
    return f"<details><summary>{label}</summary>\n\n{fence}\n\n</details>"

# Tool calls/results are wrapped in classed <details> so the HTML renderer can present them as
# compact, collapsible cards (and plain-Markdown viewers still get a working disclosure widget).
def summarize_input(name, inp):
    """A short, human one-liner describing what a tool call does (first useful field)."""
    if not isinstance(inp, dict):
        return ""
    for k in ("description", "command", "file_path", "path", "query", "pattern",
              "url", "prompt", "content", "old_string"):
        v = inp.get(k)
        if isinstance(v, str) and v.strip():
            s = v.strip().splitlines()[0]
            return s[:90] + ("…" if len(s) > 90 else "")
    return ""

def tool_body(name, inp):
    """Render a tool's input the way a human reads it: shell commands as a terminal block,
    file tools as their path, everything else as JSON (minus the description already shown)."""
    if not isinstance(inp, dict):
        return f"```json\n{hard_cap(as_text(inp))}\n```"
    n = name.lower()
    if n == "bash" and isinstance(inp.get("command"), str):
        return f"```bash\n{hard_cap(inp['command'].strip())}\n```"
    if n in ("read", "write") and isinstance(inp.get("file_path"), str):
        extra = inp.get("content")
        out = f"`{inp['file_path']}`"
        if isinstance(extra, str) and n == "write":
            out += f"\n\n```\n{hard_cap(extra)}\n```"
        return out
    if n == "edit" and isinstance(inp.get("file_path"), str):
        o, w = inp.get("old_string", ""), inp.get("new_string", "")
        return (f"`{inp['file_path']}`\n\n```diff\n"
                + "".join("- " + l + "\n" for l in str(o).splitlines())
                + "".join("+ " + l + "\n" for l in str(w).splitlines()) + "```")
    d = {k: v for k, v in inp.items() if k != "description"}  # description is in the summary
    return f"```json\n{hard_cap(as_text(d))}\n```"

def tool_call_card(name, inp):
    hint = summarize_input(name, inp)
    summary = f"🔧 <b>{html.escape(name)}</b>" + (f" — {html.escape(hint)}" if hint else "")
    return f'<details class="tool" open><summary>{summary}</summary>\n\n{tool_body(name, inp)}\n\n</details>'

def tool_result_card(rt, err):
    rt = hard_cap(rt)
    lines = rt.count("\n") + 1
    # Always open: the HTML clamps the body to ~5 lines and offers a "Show all" button, so there
    # is no collapse toggle — the content is visible by default.
    summary = f'📤 result{err} · {lines} line' + ("s" if lines != 1 else "")
    return f'<details class="toolres" open><summary>{summary}</summary>\n\n```\n{rt}\n```\n\n</details>'

# ── content-block extraction ────────────────────────────────────────────────
def blocks_of(content):
    if isinstance(content, str):
        return [("text", content)]
    out = []
    if isinstance(content, list):
        for b in content:
            if not isinstance(b, dict):
                out.append(("text", str(b))); continue
            bt = b.get("type")
            if bt == "text":          out.append(("text", b.get("text", "")))
            elif bt == "thinking":    out.append(("thinking", b.get("thinking") or b.get("text") or ""))
            elif bt == "tool_use":    out.append(("tool_use", b))
            elif bt == "tool_result": out.append(("tool_result", b))
            elif bt == "image":       out.append(("image", b))
    return out

def result_payload(b):
    """Flatten a tool_result's content into (text, [image_md_refs]); images are cached."""
    c = b.get("content")
    if isinstance(c, str):
        return c, []
    if isinstance(c, list):
        parts, imgs = [], []
        for x in c:
            if isinstance(x, dict):
                if x.get("type") == "image":
                    ref = save_image(x.get("source"))
                    imgs.append(f"![image]({ref})" if ref else "🖼️ _[image]_")
                else:
                    parts.append(x.get("text", ""))
            else:
                parts.append(str(x))
        return "\n".join(p for p in parts if p), imgs
    return "", []

# ── slash-command / caveat compaction ───────────────────────────────────────
CAVEAT_RE = re.compile(r"<local-command-caveat>.*?</local-command-caveat>", re.S)
CMD_NAME  = re.compile(r"<command-name>(.*?)</command-name>", re.S)
CMD_ARGS  = re.compile(r"<command-args>(.*?)</command-args>", re.S)
STDOUT_RE = re.compile(r"<local-command-stdout>(.*?)</local-command-stdout>", re.S)

def compact_user_text(tx):
    """Turn the noisy local-command envelope into one tidy line, or None to drop it."""
    if CAVEAT_RE.search(tx) and not CMD_NAME.search(tx):
        return None  # pure caveat wrapper → drop
    m = CMD_NAME.search(tx)
    if m:
        name = m.group(1).strip()
        am = CMD_ARGS.search(tx)
        args = am.group(1).strip() if am else ""
        return f"⌘ **{name}**" + (f" `{args}`" if args else "")
    m = STDOUT_RE.search(tx)
    if m:
        return fold(m.group(1).strip(), summary="command output")
    return CAVEAT_RE.sub("", tx).strip() or None

# `@path` file references (as typed in Claude Code) → links to the real file. Resolved to an
# absolute path against the session's cwd, so href="/abs/path" opens under file:// from any depth.
AT_RE = re.compile(r"(?<![\w/@.])@([\w./~-]+[\w])")

def linkify_ats(tx, cwd):
    def repl(m):
        rel = m.group(1)
        if rel.startswith("~"):
            target = os.path.expanduser(rel)
        elif rel.startswith("/"):
            target = rel
        elif cwd:
            target = os.path.normpath(os.path.join(cwd, rel))
        else:
            return m.group(0)
        # Links point at the .md itself: HTML conversion is retired (the user, 2026-10-16 and
        # 2026-10-30 — "stop doing the html files for md"), so an .html target would be dead.
        return f"[@{rel}]({target})"
    return AT_RE.sub(repl, tx)

# ── load events ──────────────────────────────────────────────────────────────
events = []
with open(src, "r", errors="replace") as f:
    for ln in f:
        ln = ln.strip()
        if not ln:
            continue
        try:
            events.append(json.loads(ln))
        except Exception:
            continue

# The session's working directory (base for resolving `@path` references into real links).
CWD = next((e.get("cwd") for e in events if isinstance(e, dict) and e.get("cwd")), "")

# ── build messages ───────────────────────────────────────────────────────────
ROLE_LABEL = {"user": "🧑 User", "assistant": "🤖 Assistant",
              "tool": "🛠️ Tool", "subagent": "🐝 Subagent", "summary": "📌 Summary"}
messages, models, timestamps = [], set(), []

for e in events:
    t = e.get("type")
    if t == "summary":
        messages.append({"role": "summary", "ts": None,
                         "parts": [as_text(e.get("summary", "")).strip()]})
        continue
    if t not in ("user", "assistant"):
        continue
    msg = e.get("message", {}) or {}
    role = msg.get("role", t)
    ts = e.get("timestamp")
    if ts:
        timestamps.append(ts)
    if isinstance(msg.get("model"), str):
        models.add(msg["model"])
    sidechain = bool(e.get("isSidechain"))

    parts = []
    only_tool_result = True   # becomes False the moment a non-tool_result block appears
    for kind, b in blocks_of(msg.get("content")):
        if kind == "text":
            tx = (b or "").strip()
            if not tx:
                continue
            if role == "user":
                tx = compact_user_text(tx)
                if tx is None:
                    continue
            tx = linkify_ats(tx, CWD)
            only_tool_result = False
            parts.append(tx)
        elif kind == "thinking":
            tx = (b or "").strip()
            if tx:
                only_tool_result = False
                parts.append("<details><summary>💭 thinking</summary>\n\n" + hard_cap(tx) + "\n\n</details>")
        elif kind == "tool_use":
            only_tool_result = False
            parts.append(tool_call_card(b.get("name", "?"), b.get("input", {})))
        elif kind == "tool_result":
            rt, imgs = result_payload(b)
            rt = rt.strip()
            err = " ⚠️ error" if b.get("is_error") else ""
            if rt:
                parts.append(tool_result_card(rt, err))
            parts.extend(imgs)  # images render as pictures, outside the code card
            if not rt and not imgs and err:
                parts.append(f"📤 result{err}")
        elif kind == "image":
            only_tool_result = False
            ref = save_image(b.get("source"))
            parts.append(f"![image]({ref})" if ref else "🖼️ _[image]_")

    if not parts:
        continue

    # Classify: a "user" turn carrying only tool_result blocks is really tool output;
    # an assistant turn on a sidechain is a subagent.
    eff_role = role
    if role == "user" and only_tool_result:
        eff_role = "tool"
    elif sidechain and role == "assistant":
        eff_role = "subagent"
    messages.append({"role": eff_role, "ts": ts, "parts": parts})

# ── header ───────────────────────────────────────────────────────────────────
def short_ts(ts):
    return (ts or "").replace("T", " ").split(".")[0].replace("Z", " UTC")

span = f" · {short_ts(min(timestamps))} → {short_ts(max(timestamps))}" if timestamps else ""
model_line = ", ".join(sorted(models)) if models else "—"

# The output .md lives in docs/memory/sessions/; expose the local copy path so the transcript is
# easy to trace to its source. (No HTML sibling any more — conversion is retired.)
stem = os.path.splitext(os.path.basename(dst))[0]
copy_rel = os.path.join("docs", "memory", "sessions", stem + ".json")
out = [
    "# Session transcript",
    "",
    f"_Rendered from `{src}`_  ",
    f"_Local copy: `{copy_rel}`_  ",
    f"_{len(events)} raw events · {len(messages)} messages{span} · model(s): {model_line}_  ",
    "_auto-generated by `render_session.sh`, do not hand-edit._",
    "",
]

# ── emit messages with machine-readable markers ──────────────────────────────
for i, m in enumerate(messages):
    role = m["role"]
    label = ROLE_LABEL.get(role, role)
    ts_attr = f' ts="{html.escape(m["ts"], quote=True)}"' if m.get("ts") else ""
    out.append(f'<!--msg role="{role}"{ts_attr} n="{i}"-->')
    if role == "summary":
        out += ["> 📌 **Summary:** " + m["parts"][0], "", "---", ""]
        continue
    out.append(f"### {label}")
    if m.get("ts"):
        out.append(f"<sub>{short_ts(m['ts'])}</sub>\n")
    out.append("\n\n".join(m["parts"]))
    out += ["", "---", ""]

with open(dst, "w") as f:
    f.write("\n".join(out))
print(f"rendered {len(messages)} messages → {dst}")
PY
