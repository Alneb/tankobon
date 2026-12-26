#!/usr/bin/env python3
"""The app used as a person would, on an emulator, against a real server: each step looks for what should be on the
screen, and leaves a picture. Usage: walk.py <server address> <folder for the pictures> [eink]"""
import json, pathlib, re, subprocess, sys, time, urllib.request
import xml.etree.ElementTree as ET

SERVER, SHOTS = sys.argv[1], pathlib.Path(sys.argv[2])
EINK = "eink" in sys.argv[3:]
APP = "io.github.alneb.tankobon.debug"
shot = 0


def adb(*args, **kw):
    return subprocess.run(["adb", *args], check=True, capture_output=True, timeout=60, **kw).stdout


def sh(command):
    return adb("shell", command).decode(errors="replace")


def nodes():
    for _ in range(4):
        try:
            text = adb("exec-out", "uiautomator dump /dev/tty").decode(errors="replace")
            return [n.attrib for n in ET.fromstring(text[text.index("<?xml") : text.rindex(">") + 1]).iter("node")]
        except (ValueError, ET.ParseError, subprocess.CalledProcessError):
            time.sleep(0.5)
    return []


def find(what):
    """A node whose text or description matches, the smallest first."""
    hits = [n for n in nodes() if re.search(what, n["text"]) or re.search(what, n["content-desc"])]
    return hits[0] if hits else None


def middle(n):
    a, b, c, d = map(int, re.findall(r"\d+", n["bounds"]))
    return (a + c) // 2, (b + d) // 2


def picture(name):
    global shot
    shot += 1
    (SHOTS / f"{shot:02d}-{name}.png").write_bytes(adb("exec-out", "screencap -p"))


def colour():
    """Of the page, beside what is drawn on it."""
    w, h = map(int, re.findall(r"(\d+)x(\d+)", sh("wm size"))[-1])
    taken = sorted(SHOTS.glob("*.png"))[-1]
    spot = f"40x40+{int(w * 0.08)}+{int(h * 0.7)}"
    out = subprocess.run(["convert", taken, "-crop", spot, "-resize", "1x1!", "-depth", "8", "rgb:-"], check=True, capture_output=True).stdout
    return tuple(out[:3])


def see(what, seconds=25):
    end = time.time() + seconds
    while time.time() < end:
        n = find(what)
        if n:
            return n
        time.sleep(0.4)
    picture("FAILED")
    seen = [n["text"] or n["content-desc"] for n in nodes()]
    sys.exit(f"not on the screen: {what!r}\nthere is: {[s for s in seen if s]}\n{sh('logcat -d -b crash | tail -40')}")


def tap(what):
    x, y = middle(see(what))
    sh(f"input tap {x} {y}")
    time.sleep(0.6)


def tap_at(fx, fy):
    w, h = map(int, re.findall(r"(\d+)x(\d+)", sh("wm size"))[-1])
    sh(f"input tap {int(w * fx)} {int(h * fy)}")
    time.sleep(0.8)


def back():
    sh("input keyevent BACK")
    time.sleep(0.6)


def step(name):
    print(f"{time.strftime('%X')} {name}", flush=True)


SHOTS.mkdir(parents=True, exist_ok=True)
sh(f"pm grant {APP} android.permission.POST_NOTIFICATIONS")
sh("settings put system accelerometer_rotation 0")
# Android's own words over the first full screen.
sh("settings put secure immersive_mode_confirmations confirmed")

step("connect")
sh(f"am start -W -n {APP}/io.github.alneb.tankobon.MainActivity")
see("^Connect$")
picture("sign-in")
tap("manga.example.org")
sh(f"input text {SERVER}")
sh("input keyevent ENTER")
see("Paper Moon")

if EINK:
    step("e-ink on")
    tap("^More$")
    tap("^Settings$")
    see("E-ink screen")
    tap("^On$")
    time.sleep(1)
    picture("settings")
    back()
    tap("^Library$")
    see("Paper Moon")
time.sleep(1.5)
picture("library")

step("a series")
tap("Paper Moon")
see("Start with")
see("chapter missing")
picture("series")

first = None
for number, kind in ((1, "jpg"), (2, "avif"), (3, "jxl"), (5, "webp")):
    step(f"read {kind}")
    for _ in range(4):
        if find(f"^Chapter 00{number}$"):
            break
        sh("input swipe 500 1500 500 900 300")
        time.sleep(0.8)
    tap(f"^Chapter 00{number}$")
    see("^Page 1$")
    see("^1 / ")
    time.sleep(0.7)
    picture(f"page-{kind}")
    # Every first page has the same colour: a decoder that garbles shows here.
    is_, first = colour(), first or colour()
    if max(abs(a - b) for a, b in zip(is_, first)) > 12:
        sys.exit(f"the {kind} page is {is_}, the first was {first}")
    # Right to left: the left side goes on.
    tap_at(0.1, 0.5)
    see("^2 / ")
    back()
    see("Paper Moon")

step("the reader's bars and settings")
tap("Continue with")
see("^Page ")
tap_at(0.5, 0.5)
see("Reader settings")
picture("bars")
tap("Reader settings")
see("This series reads")
time.sleep(0.8)
picture("reader-settings")
back()
back()
back()

step("write on a page")
tap("Continue with")
see("^Page ")
tap_at(0.5, 0.5)
see("Reader settings")
if find("Write on the page"):
    sys.exit("the pen shows on a device without one")
tap_at(0.5, 0.5)
w, h = map(int, re.findall(r"(\d+)x(\d+)", sh("wm size"))[-1])
# A pen touches the screen: from now on there is one.
sh(f"input stylus tap {w // 2} {h // 2}")
tap("Write on the page")
see("Stop writing")
time.sleep(1)
# A finger writes when it is told to; then the pen, and a finger turns pages again.
tap("A finger turns pages")
see("A finger writes")
sh(f"input swipe {int(w * 0.25)} {int(h * 0.62)} {int(w * 0.75)} {int(h * 0.66)} 400")
see("^Notes on page")
tap("^Undo$")
time.sleep(1)
if find("^Notes on page"):
    sys.exit("undo left the line")
tap("A finger writes")
sh(f"input stylus swipe {int(w * 0.25)} {int(h * 0.62)} {int(w * 0.75)} {int(h * 0.66)} 400")
see("^Notes on page")
tap("^Red$")
sh(f"input stylus swipe {int(w * 0.25)} {int(h * 0.7)} {int(w * 0.75)} {int(h * 0.68)} 400")
see("A finger turns pages")
time.sleep(1)
picture("writing")
tap("Stop writing")
back()
back()
back() if find("Paper Moon") and not find("^More$") else None
tap("^More$")
tap("^Notes$")
see("Paper Moon")
picture("notes")
tap("^Page \\d")
see("^Notes on page")
picture("note")
# They reach the server.

host = SERVER.replace("10.0.2.2", "localhost")
host = host if host.startswith("http") else "http://" + host
for _ in range(20):
    pages = json.load(urllib.request.urlopen(f"{host}/api/notes"))["pages"]
    if pages and len(pages[0]["strokes"]) == 2:
        break
    time.sleep(1)
else:
    sys.exit(f"the server has {pages}")
back()
back()

step("from chapter to chapter")
tap("^Library$") if find("^Library$") else back()
tap("Paper Moon")


def turn_until(what, name):
    for _ in range(9):
        if find(what):
            return
        tap_at(0.1, 0.5)
    picture("FAILED")
    sys.exit(f"{name}: {what!r} never came")


def open_chapter(number):
    for _ in range(4):
        if find(f"^Chapter 00{number}$"):
            break
        sh("input swipe 500 1500 500 900 300")
        time.sleep(0.8)
    tap(f"^Chapter 00{number}$")
    see("^\\d / ")


# The last page of one is followed by the first of the next, and back.
open_chapter(1)
turn_until("^5 / 5$", "the last page")
time.sleep(2)
tap_at(0.1, 0.5)
picture("next-chapter")
see("^1 / 4$")
see("^Page 1$")
tap_at(0.9, 0.5)
see("^5 / 5$")
back()
# Between two that do not follow each other the reader stops and says so.
open_chapter(3)
turn_until("missing between", "the gap")
picture("gap")
tap("^Read on$")
see("^1 / 3$")
back()
see("Paper Moon")
back()

step("a strip")
tap("^Library$") if find("^Library$") else back()
tap("Tall Tower")
tap("Start with")
see("^Page 1$")
time.sleep(2)
picture("strip")
tap_at(0.5, 0.9)
time.sleep(1)
picture("strip-further")
for _ in range(30):
    if find("^\\d / 3$"):
        break
    sh(f"input swipe {w // 2} {int(h * 0.8)} {w // 2} {int(h * 0.3)} 250")
    time.sleep(0.5)
else:
    sys.exit("the strip does not go on into the next chapter")
picture("strip-next")
back()

step("keep a chapter, then read it with the server away")
see("Tall Tower")
tap("Keep chapters on this device")
tap("^Everything$")
if not EINK:
    see("On this device", 60)
sh("svc wifi disable; svc data disable")
time.sleep(2)
sh(f"am force-stop {APP}")
sh(f"am start -W -n {APP}/io.github.alneb.tankobon.MainActivity")
see("Offline")
picture("offline")
if not EINK:
    tap("Tall Tower")
    tap("^Chapter 001$")
    see("^Page ")
    time.sleep(1)
    picture("offline-page")
    back()
sh("svc wifi enable; svc data enable")
time.sleep(4)

step("the other screens")
sh(f"am force-stop {APP}")
sh(f"am start -W -n {APP}/io.github.alneb.tankobon.MainActivity")
for name in ("Updates", "History", "Browse", "More"):
    tap(f"^{name}$")
    time.sleep(2)
    picture(name.lower())
tap("^Downloads$")
time.sleep(1)
picture("downloads")
back()
tap("^The server’s settings$")
see("Look for them")
picture("server-settings")

crashes = sh("logcat -d -b crash")
if APP in crashes:
    sys.exit("it crashed:\n" + crashes[-3000:])
print("all there")
