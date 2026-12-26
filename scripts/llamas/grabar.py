#!/usr/bin/env python3
"""Graba los gráficos de llamas de cada acción, en Rust y en la interfaz.

    grabar.py CASA PROGRAMA-DE-compilar.sh CARPETA [acción ...]

CASA es la carpeta de `medir.py casa`. Acciones: las de ACTIONS (todas si no se
dice) y «cero» (primer arranque, sin nada guardado). Necesita python-websockets.
"""
import asyncio
import json
import os
import pathlib
import re
import signal
import subprocess
import sys
import time
import urllib.request

import websockets

HERE = pathlib.Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
import benchmark as b  # noqa: E402
import llamas  # noqa: E402
import medir  # noqa: E402

CARDS = ".page.browse .content .app-card"
ROWS = ".view.active .list .row .main"
ALL = medir.CHIP % (".page.browse .cats .chip", 1)
TAB = "[...document.querySelectorAll('.tabs button')].find((x) => x.innerText.startsWith('%s')).click()"
FILL = "{ const i = document.querySelector('.view.active .filter input'); i.value = '%s'; i.dispatchEvent(new Event('input', { bubbles: true })); }"
ONLY = "[...document.querySelectorAll('.view.active .filters > .chip')].at(-1).click()"
settled = lambda sel, act: (medir.SETTLED.replace("ACTION", act), sel)  # noqa: E731
# acción: (lo que se hace antes, lo que se graba)
ACTIONS = {
    "buscar": ([], [(b.SEARCH, w[:i]) for w in ("firefox", "video", "music") for i in range(1, len(w) + 1)]),
    "filtros": ([], [settled(CARDS, medir.CHIP % (".page.browse .cats .chip", i)) for i in (1, 3, 4, 5, 6, 7, 8)] + [settled(CARDS, medir.CHIP % (".page.browse .hero .chip", i)) for i in (2, 1, 0)]),
    "bajar-todas": ([settled(CARDS, ALL)], [(medir.WHEEL, ".page.browse", 6)]),
    "instaladas": ([], [settled(ROWS, TAB % "Installed")]),
    "instaladas-paquetes": ([settled(ROWS, TAB % "Installed")], [settled(ROWS, ONLY)]),
    "instaladas-filtrar": ([settled(ROWS, TAB % "Installed"), settled(ROWS, ONLY)], [settled(ROWS, FILL % x) for x in ("l", "li", "lib", "")]),
    "instaladas-bajar": ([settled(ROWS, TAB % "Installed"), settled(ROWS, ONLY)], [(medir.WHEEL, ".view.active .page", 6)]),
}


class Page:
    """La página por el inspector web de WebKit."""

    def __init__(self, ws):
        self.ws, self.n, self.target, self.waiting, self.samples = ws, 0, None, {}, None

    async def listen(self):
        async for raw in self.ws:
            m = json.loads(raw)
            if m.get("method") == "Target.targetCreated" and m["params"]["targetInfo"]["type"] == "page":
                self.target = m["params"]["targetInfo"]["targetId"]
            elif m.get("method") == "Target.dispatchMessageFromTarget":
                x = json.loads(m["params"]["message"])
                if x.get("method") == "ScriptProfiler.trackingComplete":
                    self.samples = x["params"].get("samples", {}).get("stackTraces", [])
                elif x.get("id") in self.waiting:
                    self.waiting.pop(x["id"]).set_result(x)

    async def send(self, method, **params):
        self.n += 1
        f = self.waiting[self.n] = asyncio.get_running_loop().create_future()
        msg = json.dumps({"id": self.n, "method": method, "params": params})
        await self.ws.send(json.dumps({"id": self.n + 10**6, "method": "Target.sendMessageToTarget", "params": {"targetId": self.target, "message": msg}}))
        return await asyncio.wait_for(f, 60)

    async def run(self, code, *args):
        body = b.JS % code
        await self.send("Runtime.evaluate", expression=f"window.__r = undefined; (function () {{ {body} }}).apply(null, {json.dumps(args)}.concat([(r) => (window.__r = JSON.stringify(r ?? null))])); 1")
        for _ in range(1200):
            r = (await self.send("Runtime.evaluate", expression="window.__r", returnByValue=True))["result"]["result"].get("value")
            if r is not None:
                v = json.loads(r)
                if isinstance(v, dict) and v.get("error"):
                    sys.exit("En la página: " + v["error"])
                return v
            await asyncio.sleep(0.1)
        sys.exit("La página no contesta.")


def fold(samples):
    out = {}
    for s in samples:
        k = ";".join(["interfaz"] + [f"{f['name'] or '(anónima)'} {pathlib.PurePath(f['url']).name}:{f['line']}".replace(";", ":") for f in reversed(s["stackFrames"])])
        out[k] = out.get(k, 0) + 1
    return "".join(f"{k} {n}\n" for k, n in out.items())


async def record(lab, casa, binary, out, name):
    raw = out / "pilas"
    raw.mkdir(parents=True, exist_ok=True)
    rust = raw / f"{name}-rust.txt"
    rust.unlink(missing_ok=True)
    port = 21000 + os.getpid() % 9000
    env = {**lab.env, "LINUX_STORE_PERFIL": str(rust), "WEBKIT_INSPECTOR_HTTP_SERVER": f"127.0.0.1:{port}"}
    for k in ("TAURI_WEBVIEW_AUTOMATION", "TAURI_AUTOMATION"):
        env.pop(k, None)
    p = subprocess.Popen([medir.with_packages(lab, casa, binary)], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    lab.procs.append(p)

    def flip(wait):
        """Para (y escribe) o vuelve a empezar el muestreo de Rust."""
        os.kill(medir.inner(p.pid), signal.SIGUSR2)
        if wait:
            lab.wait(rust.exists, "las pilas de Rust", 60)
        time.sleep(0.3)

    try:
        js = []
        if name in ("arranque", "cero"):
            time.sleep(12 if name == "arranque" else 40)
            flip(True)
        else:
            path = None
            for _ in range(100):
                try:
                    path = re.search(r"/socket/[\w/]+", urllib.request.urlopen(f"http://127.0.0.1:{port}/").read().decode())
                except OSError:
                    pass
                if path:
                    break
                time.sleep(0.1)
            async with websockets.connect(f"ws://127.0.0.1:{port}{path[0]}", max_size=None, ping_interval=None) as ws:
                page = Page(ws)
                task = asyncio.create_task(page.listen())
                while not page.target:
                    await asyncio.sleep(0.05)
                # Antes está la página en blanco: lo que se mande ahí se pierde al navegar.
                while not (await page.send("Runtime.evaluate", expression="!!document.querySelector('.tabs button')", returnByValue=True))["result"]["result"].get("value"):
                    await asyncio.sleep(0.05)
                await page.run(b.CARDS)
                await asyncio.sleep(10)
                before, what = ACTIONS[name]
                for c in before:
                    await page.run(*c)
                flip(True)
                rust.unlink()
                flip(False)
                await page.send("ScriptProfiler.startTracking", includeSamples=True)
                for c in what:
                    await page.run(*c)
                await page.send("ScriptProfiler.stopTracking")
                while page.samples is None:
                    await asyncio.sleep(0.1)
                js = page.samples
                flip(True)
                task.cancel()
        for kind, text in (("rust", rust.read_text()), ("js", fold(js))):
            f = raw / f"{name}-{kind}.txt"
            f.write_text(text)
            stacks = llamas.read(f)
            if stacks:
                llamas.render(stacks, out / f"{name}-{kind}.svg", f"Linux Store: {name} ({'Rust' if kind == 'rust' else 'interfaz'})")
            print(f"{name}-{kind}: {sum(n for _, n in stacks)} muestras", flush=True)
    finally:
        lab.stop(p)


def main():
    casa, binary, out = sys.argv[1], os.path.abspath(sys.argv[2]), pathlib.Path(sys.argv[3])
    lab = b.Lab(False)
    for name in sys.argv[4:] or ["cero", "arranque", *ACTIONS]:
        lab.new_home() if name == "cero" else medir.with_home(lab, casa)
        asyncio.run(record(lab, casa, binary, out, name))


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    main()
