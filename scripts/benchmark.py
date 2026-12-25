#!/usr/bin/env python3
"""Measures how fast Linux Store opens, searches and scrolls, and its memory use.

    scripts/benchmark.py path/to/linux-store              all the measurements
    scripts/benchmark.py path/to/linux-store --runs 5     fewer repetitions
    scripts/benchmark.py path/to/linux-store --json r.json

It drives the released program, not a special build, through WebKitWebDriver.
The app runs in its own invisible screen with an empty temporary home folder,
so your settings, your catalog and your desktop are not touched. It installs
nothing: it only opens the app, searches and scrolls.

You need Python 3, dbus-daemon, WebKitWebDriver (package webkit2gtk-4.1 on Arch,
webkit2gtk-driver on Debian and Ubuntu, webkit2gtk4.1-devel on Fedora) and
kwin_wayland or Xvfb for the invisible screen. The catalog is whatever your
distribution and Flathub offer on this computer, so results are only comparable
between computers together with the number of apps, which is printed too. Close
other programs first: the load average is printed so you can tell a busy run.

What each figure means:
  first run    from launching the program with no saved data to the first app
               cards, with the catalog still being built (once)
  open         from launching the program to the first app cards on the home
               page, with the catalog already saved
  first search from the first change in the search box to the first results on
               screen, right after opening
  typing       the same for every further letter typed. Both include the 40 ms
               the app waits on purpose in case another letter follows
  scrolling    time between frames while going down the list of all apps
  memory       PSS of the program and its WebKit processes: shared pages are
               split between the programs that use them. Taken when the update
               check of the start (pacman, apt, flatpak...) has finished
"""
import argparse
import atexit
import glob
import json
import os
import platform
import shutil
import signal
import sqlite3
import statistics as st
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

WORDS = ["firefox", "video editor", "gimp", "music", "steam"]
SIZE = (1280, 800)
BUS = """<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:dir=%s</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>"""

# In the page: `painted` resolves once the change is on screen, not just in the document.
JS = """
const done = arguments[arguments.length - 1];
const frame = () => new Promise((r) => requestAnimationFrame(r));
const painted = async () => { await frame(); await new Promise((r) => setTimeout(r)); };
const until = async (ok) => { while (!ok()) await frame(); };
const box = document.querySelector("label.search input");
const type = (v) => { box.value = v; box.dispatchEvent(new Event("input", { bubbles: true })); };
(async () => { %s })().then(done, (e) => done({ error: String(e) }));
"""
CARDS = """
const there = !!document.querySelector(".home .app-card");
const splash = () => document.querySelector("#splash:not(.out)");
await until(() => document.querySelector(".home .app-card") && !splash());
await painted();
return { at: Date.now(), there };
"""
SEARCH = """
const q = arguments[0], t = performance.now();
type(q);
await until(() => {
  const s = document.querySelector(".results .count, .results .empty");
  return s && s.textContent.includes(q.trim());
});
await painted();
return performance.now() - t;
"""
SCROLL = """
type("");
await frame();
[...document.querySelectorAll(".cats .chip")][1].click();
await until(() => document.querySelectorAll(".page.browse .content .app-card").length >= 24);
await new Promise((r) => setTimeout(r, 1500));
const page = document.querySelector(".page.browse"), gaps = [], end = performance.now() + arguments[0] * 1000;
let last = await frame();
while (last < end) {
  page.scrollTop += 30;
  const now = await frame();
  gaps.push(now - last);
  last = now;
}
return { gaps, cards: page.querySelectorAll(".content .app-card").length, px: page.scrollTop, visible: document.visibilityState };
"""


class Lab:
    """Invisible screen, private D-Bus and temporary home folder."""

    def __init__(self, software, size=SIZE, scales=(1,)):
        self.dir = tempfile.mkdtemp(prefix="linux-store-bench-")
        self.procs = []
        atexit.register(self.close)
        run = os.path.join(self.dir, "run")
        os.makedirs(run, mode=0o700)
        keep = ("PATH", "LANG", "LC_ALL", "USER", "LOGNAME", "XDG_DATA_DIRS", "XDG_CONFIG_DIRS")
        self.env = {k: v for k, v in os.environ.items() if k in keep}
        self.env.update(HOME=os.path.join(self.dir, "home"), XDG_RUNTIME_DIR=run, GSETTINGS_BACKEND="memory", NO_AT_BRIDGE="1",
                        TAURI_WEBVIEW_AUTOMATION="true", TAURI_AUTOMATION="true",
                        PULSE_SERVER="unix:/nonexistent", PIPEWIRE_REMOTE="/nonexistent")
        if software:
            self.env.update(LIBGL_ALWAYS_SOFTWARE="1", __GLX_VENDOR_LIBRARY_NAME="mesa")
        conf = os.path.join(self.dir, "bus.conf")
        with open(conf, "w") as f:
            f.write(BUS % run)
        bus = self.start(["dbus-daemon", f"--config-file={conf}", "--nofork", "--print-address"], stdout=subprocess.PIPE)
        self.env["DBUS_SESSION_BUS_ADDRESS"] = bus.stdout.readline().decode().strip()
        if shutil.which("kwin_wayland"):
            self.screen = "kwin_wayland --virtual"
            self.start(["kwin_wayland", "--virtual", "--width", str(size[0]), "--height", str(size[1]), "--output-count", str(len(scales)), "--socket", "bench", "--no-lockscreen", "--no-global-shortcuts"])
            self.wait(lambda: os.path.exists(os.path.join(run, "bench")), "the invisible screen")
            self.env.update(WAYLAND_DISPLAY="bench", GDK_BACKEND="wayland")
            # KWin's own --scale makes a bigger screen, not a scaled one.
            if any(s != 1 for s in scales):
                subprocess.run(["kscreen-doctor"] + [f"output.{i + 1}.scale.{s}" for i, s in enumerate(scales)], env={**self.env, "QT_QPA_PLATFORM": "wayland"}, check=True, timeout=30,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                time.sleep(1)
        elif shutil.which("Xvfb"):
            self.screen = "Xvfb"
            r, w = os.pipe()
            self.start(["Xvfb", "-displayfd", str(w), "-nolisten", "tcp", "-screen", "0", "%dx%dx24" % SIZE], pass_fds=[w])
            os.close(w)
            self.env.update(DISPLAY=":" + os.read(r, 16).decode().strip(), GDK_BACKEND="x11", WEBKIT_DISABLE_DMABUF_RENDERER="1")
        else:
            sys.exit("Install kwin_wayland or Xvfb: the app needs an invisible screen.")

    def new_home(self):
        shutil.rmtree(self.env["HOME"], ignore_errors=True)
        conf = os.path.join(self.env["HOME"], ".config", "linux-store")
        os.makedirs(conf)
        with open(os.path.join(conf, "settings.json"), "w") as f:
            json.dump({"flatpak_scope": "system", "welcomed": True, "language": "en"}, f)

    def start(self, cmd, stdout=subprocess.DEVNULL, **kw):
        p = subprocess.Popen(cmd, env=self.env, stdout=stdout, stderr=subprocess.DEVNULL, start_new_session=True, **kw)
        self.procs.append(p)
        return p

    @staticmethod
    def wait(ok, what, secs=20):
        end = time.time() + secs
        while not ok():
            if time.time() > end:
                sys.exit(f"Timed out waiting for {what}.")
            time.sleep(0.02)

    def stop(self, p):
        try:
            os.killpg(p.pid, signal.SIGTERM)
            p.wait(5)
        except ProcessLookupError:
            pass
        except subprocess.TimeoutExpired:
            os.killpg(p.pid, signal.SIGKILL)
            p.wait()
        self.procs.remove(p)

    def close(self):
        for p in reversed(self.procs[:]):
            self.stop(p)
        shutil.rmtree(self.dir, ignore_errors=True)


def children(pid):
    out = []
    for f in glob.glob(f"/proc/{pid}/task/*/children"):
        try:
            for c in open(f).read().split():
                out += [int(c)] + children(int(c))
        except OSError:
            pass
    return out


class DriverError(Exception):
    """WebKitWebDriver refused an order."""


class App:
    """One launch of the program, controlled through WebKitWebDriver."""

    def __init__(self, lab, binary):
        self.lab = lab
        port = 20000 + os.getpid() % 20000
        self.url = f"http://127.0.0.1:{port}/session"
        self.driver = lab.start([shutil.which("WebKitWebDriver"), f"--port={port}"])
        caps = {"capabilities": {"alwaysMatch": {"webkitgtk:browserOptions": {"binary": binary, "args": []}}}}
        for _ in range(200):
            try:
                self.id = self.call("", caps)["sessionId"]
                break
            except DriverError as e:
                sys.exit(f"The program could not be opened: {e}")
            except OSError:
                time.sleep(0.02)
        else:
            sys.exit("WebKitWebDriver does not answer.")
        self.call("/timeouts", {"script": 180000})
        self.pid = children(self.driver.pid)[0]
        ticks = int(open(f"/proc/{self.pid}/stat").read().rsplit(")", 1)[1].split()[19])
        up = time.time() - time.clock_gettime(time.CLOCK_BOOTTIME)
        self.born = (up + ticks / os.sysconf("SC_CLK_TCK")) * 1000
        # The window starts blank: wait for the app's own page.
        for _ in range(500):
            try:
                if self.js("return location.protocol") == "tauri:":
                    return
            except DriverError:
                pass
            time.sleep(0.01)
        sys.exit("The app's page did not load.")

    def call(self, path, body):
        url = self.url + (f"/{self.id}{path}" if path else "")
        r = urllib.request.Request(url, json.dumps(body).encode(), {"Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(r, timeout=200) as f:
                return json.load(f)["value"]
        except urllib.error.HTTPError as e:
            raise DriverError(e.read().decode()[:400]) from None

    def js(self, code, *args):
        r = self.call("/execute/async", {"script": JS % code, "args": list(args)})
        if isinstance(r, dict) and r.get("error"):
            sys.exit("In the page: " + r["error"])
        return r

    def memory(self):
        """Megabytes (PSS) of the program and its WebKit processes."""
        # At startup the app also runs pacman, flatpak... to look for updates.
        # They come and go: wait for them, or the figure depends on the moment.
        def helpers():
            try:
                return [c for c in children(self.pid) if not open(f"/proc/{c}/comm").read().startswith("WebKit")]
            except OSError:
                return True
        self.lab.wait(lambda: not helpers(), "the update check to finish", 90)
        kb = 0
        for p in [self.pid] + children(self.pid):
            try:
                kb += next(int(l.split()[1]) for l in open(f"/proc/{p}/smaps_rollup") if l.startswith("Pss:"))
            except OSError:
                pass
        return kb / 1024

    def close(self):
        self.lab.stop(self.driver)
        for p in [self.pid]:
            self.lab.wait(lambda: not os.path.exists(f"/proc/{p}"), "the program to close")


def catalog(home):
    """(desktop apps as listed, packages) in the saved catalog."""
    db = sqlite3.connect(os.path.join(home, ".cache", "linux-store", "index.sqlite"), timeout=10)
    apps = db.execute("SELECT count(DISTINCT COALESCE(grp, uid)) FROM apps WHERE desktop=1").fetchone()[0]
    total = db.execute("SELECT count(*) FROM apps").fetchone()[0]
    db.close()
    return apps, total


def settle(home):
    """Waits until the catalog has stopped growing."""
    last, same = None, 0
    for _ in range(120):
        time.sleep(1)
        try:
            now = catalog(home)
        except sqlite3.Error:
            continue
        same = same + 1 if now == last and now[1] else 0
        if same >= 8:
            return now
        last = now
    sys.exit("The catalog did not finish loading in two minutes.")


def machine():
    def first(path, key):
        try:
            return next(l.split(sep, 1)[1].strip().strip('"') for l in open(path) for sep in (":", "=") if l.startswith(key) and sep in l)
        except (OSError, StopIteration):
            return "?"
    ram = int(first("/proc/meminfo", "MemTotal").split()[0]) / 1024 ** 2
    return {"cpu": first("/proc/cpuinfo", "model name"), "ram_gb": round(ram), "distro": first("/etc/os-release", "PRETTY_NAME"), "kernel": platform.release()}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("binary", help="the linux-store program")
    ap.add_argument("--runs", type=int, default=10, help="times the app is opened (default 10)")
    ap.add_argument("--scroll", type=int, default=5, metavar="SECONDS", help="seconds of scrolling in each run (default 5)")
    ap.add_argument("--software", action="store_true", help="draw without the graphics card")
    ap.add_argument("--json", metavar="FILE", help="also save every single measurement")
    a = ap.parse_args()
    binary = os.path.abspath(a.binary)
    for tool in ("WebKitWebDriver", "dbus-daemon"):
        if not shutil.which(tool):
            sys.exit(f"{tool} is not installed.")
    version = subprocess.run([binary, "--version"], capture_output=True, text=True).stdout.strip()

    lab = Lab(a.software)
    home = lab.env["HOME"]
    r = {k: [] for k in ("open", "first_search", "typing", "frames", "cards", "mem_idle", "mem_used")}
    r["late_look"] = 0
    lab.new_home()
    app = App(lab, binary)
    r["first_run"] = app.js(CARDS)["at"] - app.born
    settle(home)
    app.close()
    # Once more, so that what the first run left to download is not measured.
    app = App(lab, binary)
    app.js(CARDS)
    apps, packages = settle(home)
    app.close()

    load = [os.getloadavg()[0]]
    for n in range(a.runs):
        app = App(lab, binary)
        cards = app.js(CARDS)
        r["open"].append(cards["at"] - app.born)
        r["late_look"] += cards["there"]
        time.sleep(3)
        r["mem_idle"].append(app.memory())
        word = WORDS[n % len(WORDS)]
        r["first_search"].append(app.js(SEARCH, word[0]))
        for i in range(2, len(word) + 1):
            if word[i - 1] != " ":
                r["typing"].append(app.js(SEARCH, word[:i]))
        s = app.js(SCROLL, a.scroll)
        if s["visible"] != "visible":
            sys.exit("The window is not visible: the scrolling figures would be false.")
        r["frames"] += s["gaps"]
        r["cards"].append(s["cards"])
        r["mem_used"].append(app.memory())
        app.close()
        print(f"  run {n + 1}/{a.runs}: open {r['open'][-1]:.0f} ms, first search {r['first_search'][-1]:.0f} ms", file=sys.stderr)

    load.append(os.getloadavg()[0])
    m = machine()
    f = sorted(r["frames"])
    frame = st.median(f)
    ms = lambda v: f"median {st.median(v):.0f} ms, from {min(v):.0f} to {max(v):.0f} (n={len(v)})"
    mb = lambda v: f"median {st.median(v):.0f} MB, from {min(v):.0f} to {max(v):.0f} (n={len(v)})"
    print(f"""{version}, {apps} apps ({packages} packages in the catalog)
{m['cpu']}, {m['ram_gb']} GB, {m['distro']}, kernel {m['kernel']}
{lab.screen}, {SIZE[0]}x{SIZE[1]}, {'software drawing' if a.software else 'default drawing'}, load average {load[0]:.1f} to {load[1]:.1f}

first run     {r['first_run']:.0f} ms (n=1)
open          {ms(r['open'])}{f", {r['late_look']} of them at most that: the cards were already there" if r['late_look'] else ""}
first search  {ms(r['first_search'])}
typing        {ms(r['typing'])}
scrolling     median {frame:.1f} ms per frame, 95% under {f[int(len(f) * .95)]:.1f} ms, worst {f[-1]:.0f} ms, {100 * sum(x > frame * 1.5 for x in f) / len(f):.1f}% late (n={len(f)}, down to {st.median(r['cards']):.0f} cards)
memory        after opening: {mb(r['mem_idle'])}
              after searching and scrolling: {mb(r['mem_used'])}""")
    if a.json:
        with open(a.json, "w") as out:
            json.dump({"version": version, "apps": apps, "packages": packages, "machine": m, "screen": lab.screen, "load": load, **r}, out)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    main()
