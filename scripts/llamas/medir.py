#!/usr/bin/env python3
"""Mide lo que más pesa de la app: arranque, catálogo desde cero, búsqueda,
filtros, lista de instaladas, imágenes y reposo. Compara dos o más programas
alternándolos, con la misma carpeta personal de prueba y en una pantalla
invisible. Solo lee: no instala ni actualiza nada.

    medir.py casa CARPETA PROGRAMA                    prepara la carpeta personal (catálogo e iconos)
    medir.py uso CARPETA N SALIDA.json NOMBRE=PROGRAMA ...
    medir.py reposo CARPETA SALIDA.json NOMBRE=PROGRAMA ...
    medir.py cero N SALIDA.json NOMBRE=PROGRAMA ...   primer arranque, sin nada guardado
"""
import json
import os
import pathlib
import shutil
import signal
import statistics as st
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
import benchmark as b  # noqa: E402

TICK = os.sysconf("SC_CLK_TCK")
# Cuántas filas o tarjetas hay cuando deja de crecer, y cuánto tardó en salir la primera y la última.
SETTLED = """
const sel = arguments[0], t = performance.now(), n = () => document.querySelectorAll(sel).length;
const old = document.querySelector(sel);
ACTION;
await frame();
let first = 0, last = t, count = -1, quiet = 0, worst = 0, prev = performance.now();
while (quiet < 40) {
  await frame();
  const now = performance.now(), c = n();
  worst = Math.max(worst, now - prev); prev = now;
  if (c && !first && (document.querySelector(sel) !== old || c !== count)) { await painted(); first = performance.now() - t; }
  if (c !== count) { count = c; last = now; quiet = 0; } else quiet++;
}
return { first, last: last - t, count, worst };
"""
CHIP = "document.querySelectorAll('%s')[%d].click()"
WHEEL = """
const page = document.querySelector(arguments[0]), gaps = [], end = performance.now() + arguments[1] * 1000;
let last = await frame(), notch = 0;
while (last < end) {
  // Una muesca de la rueda cada 60 ms: la mueve la propia app.
  if (last - notch >= 60) { notch = last; page.firstElementChild.dispatchEvent(new WheelEvent("wheel", { deltaY: 120, bubbles: true, cancelable: true })); }
  const now = await frame(); gaps.push(now - last); last = now;
}
return { gaps, px: page.scrollTop, visible: document.visibilityState };
"""


def cpu(app):
    """Segundos de CPU de la app (con lo que lanzó y ya acabó) y de WebKit."""
    out = {"app": 0.0, "web": 0.0}
    for p in [app.pid] + b.children(app.pid):
        try:
            f = open(f"/proc/{p}/stat").read().rsplit(")", 1)[1].split()
        except OSError:
            continue
        out["app" if p == app.pid else "web"] += (sum(map(int, f[11:15])) if p == app.pid else int(f[11]) + int(f[12])) / TICK
    return out


def wakeups(app):
    n = 0
    for p in [app.pid] + b.children(app.pid):
        for t in b.glob.glob(f"/proc/{p}/task/*/status"):
            try:
                n += next(int(l.split()[1]) for l in open(t) if l.startswith("voluntary"))
            except (OSError, StopIteration):
                pass
    return n


def with_home(lab, template):
    shutil.rmtree(lab.env["HOME"], ignore_errors=True)
    shutil.copytree(template, lab.env["HOME"], symlinks=True)


def same_name(lab, binary):
    """NVIDIA guarda los sombreadores ya compilados por nombre de programa: con
    otro nombre se compilan otra vez (46 MB y tiempo de más al abrir)."""
    to = pathlib.Path(lab.dir) / "programas" / os.path.basename(binary) / "linux-store"
    if not to.exists():
        to.parent.mkdir(parents=True)
        shutil.copy(binary, to)
    return str(to)


def with_packages(lab, template, binary):
    """La app creyendo que todos los paquetes del equipo se eligieron a mano:
    así la lista de instaladas es larga. Es una copia: la base no se toca."""
    base = pathlib.Path(f"{os.path.abspath(template)}-paquetes")
    real = pathlib.Path("/var/lib/pacman/local")
    binary = same_name(lab, binary)
    if not real.is_dir():
        return binary
    if not base.is_dir():
        for d in real.glob("*/desc"):
            to = base / d.parent.name
            to.mkdir(parents=True)
            (to / "desc").write_text(d.read_text().replace("%REASON%\n1\n", ""))
            (to / "files").symlink_to(f"{base}-real/{d.parent.name}/files")
        shutil.copy(real / "ALPM_DB_VERSION", base)
        pathlib.Path(f"{base}-real").mkdir()
    run = pathlib.Path(lab.dir) / "con-paquetes"
    run.write_text(f'#!/bin/sh\nexec bwrap --dev-bind / / --ro-bind {real} "{base}-real" --ro-bind "{base}" {real} -- "{binary}"\n')
    run.chmod(0o755)
    return str(run)


def inner(pid):
    """bwrap se queda delante: la app es su hija."""
    if open(f"/proc/{pid}/comm").read().strip() != "bwrap":
        return pid
    return int(open(f"/proc/{pid}/task/{pid}/children").read().split()[0])


def calm(limit):
    """Hay otras mediciones en el equipo: se espera a que baje la carga."""
    for _ in range(60):
        if os.getloadavg()[0] < limit:
            return
        time.sleep(2)


def tab(app, i):
    app.js("document.querySelectorAll('.tabs button')[arguments[0]].click(); await painted(); return 1;", i)


def names(app):
    return app.js("return [...document.querySelectorAll('.tabs button')].map((b) => b.innerText.trim().split('\\n')[0]);")


def use(app):
    r = {}
    r["abrir"] = app.js(b.CARDS)["at"] - app.born
    time.sleep(6)
    c = cpu(app)
    r["abrir_cpu_app"], r["abrir_cpu_web"] = c["app"], c["web"]
    r["memoria"] = app.memory()
    typed = [app.js(b.SEARCH, w[:i]) for w in ("firefox", "video") for i in range(1, len(w) + 1)]
    r["buscar_primera"], r["buscar_letra"], r["buscar_peor"] = typed[0], st.median(typed[1:]), max(typed[1:])
    app.js("type(''); await frame(); return 1;")
    time.sleep(0.5)
    cards = ".page.browse .content .app-card"
    s = settle_after(app, cards, CHIP % (".page.browse .cats .chip", 1))
    r["todas_primera"], r["todas_entera"] = s["first"], s["last"]
    r["categoria"] = st.median(settle_after(app, cards, CHIP % (".page.browse .cats .chip", i))["first"] for i in (3, 5, 4))
    settle_after(app, cards, CHIP % (".page.browse .cats .chip", 1))
    r["fuente"] = settle_after(app, cards, CHIP % (".page.browse .hero .chip", 2))["first"]
    settle_after(app, cards, CHIP % (".page.browse .hero .chip", 0))
    before = cpu(app)
    s = app.js(WHEEL, ".page.browse", 4)
    assert s["visible"] == "visible"
    after, g = cpu(app), sorted(s["gaps"])
    r["bajar_cuadro"], r["bajar_p95"], r["bajar_peor"], r["bajar_px"] = st.median(g), g[int(len(g) * .95)], g[-1], s["px"]
    r["bajar_cpu"] = sum(after.values()) - sum(before.values())
    inst = names(app).index("Installed")
    row = ".view.active .list .row .main"
    before = cpu(app)
    s = settle_after(app, row, f"document.querySelectorAll('.tabs button')[{inst}].click()")
    r["instaladas_primera"], r["instaladas_entera"], r["instaladas_n"] = s["first"], s["last"], s["count"]
    r["instaladas_cpu"] = sum(cpu(app).values()) - sum(before.values())
    only = "[...document.querySelectorAll('.view.active .filters > .chip')].at(-1).click()"
    before = cpu(app)
    s = settle_after(app, row, only)
    r["paquetes_entera"], r["paquetes_n"], r["paquetes_peor"] = s["last"], s["count"], s["worst"]
    r["paquetes_cpu"] = sum(cpu(app).values()) - sum(before.values())
    r["memoria_paquetes"] = app.memory()
    fill = "{ const i = document.querySelector('.view.active .filter input'); i.value = '%s'; i.dispatchEvent(new Event('input', { bubbles: true })); }"
    r["filtrar_letra"] = settle_after(app, row, fill % "l")["last"]
    settle_after(app, row, fill % "lib")
    r["filtrar_borrar"] = settle_after(app, row, fill % "")["last"]
    before = cpu(app)
    s = app.js(WHEEL, ".view.active .page", 4)
    r["bajar_inst_px"], r["bajar_inst_cpu"] = s["px"], sum(cpu(app).values()) - sum(before.values())
    g = sorted(s["gaps"])
    r["bajar_inst_cuadro"], r["bajar_inst_p95"], r["bajar_inst_peor"] = st.median(g), g[int(len(g) * .95)], g[-1]
    tab(app, 0)
    r["volver_a_explorar"] = settle_after(app, ".page.browse .content .app-card", CHIP % (".page.browse .cats .chip", 0))["last"]
    r["memoria_final"] = app.memory()
    return r


def rest(app, secs=20):
    r = {}
    app.js(b.CARDS)
    time.sleep(40)
    lab = app.lab
    for name in ("visible", "oculta"):
        if name == "oculta":
            app.js("setTimeout(() => window.__TAURI_INTERNALS__.invoke('plugin:window|minimize', { label: 'main' }), 50); return 1;")
            time.sleep(4)
            r["se_oculta"] = app.js_now("return document.visibilityState")
        c, w, t = cpu(app), wakeups(app), time.time()
        time.sleep(secs)
        d, dt = cpu(app), time.time() - t
        r[f"{name}_cpu_%"] = 100 * (sum(d.values()) - sum(c.values())) / dt
        r[f"{name}_despertares_s"] = (wakeups(app) - w) / dt
    del lab
    return r


def js_now(self, code):
    return self.call("/execute/sync", {"script": code, "args": []})


b.App.js_now = js_now


def settle_after(app, sel, act):
    return app.js(SETTLED.replace("ACTION", act), sel)


def show(res):
    keys = list(dict.fromkeys(k for v in res.values() for run in v for k in run))
    print(f"{'':22}" + "".join(f"{n:>26}" for n in res))
    for k in keys:
        line = f"{k:22}"
        for v in res.values():
            x = [run[k] for run in v if k in run]
            if x and isinstance(x[0], str):
                line += f"{x[0]:>26}"
            elif x:
                line += f"{f'{st.median(x):.1f} ({min(x):.1f}-{max(x):.1f})':>26}"
        print(line)


def main():
    what, a = sys.argv[1], sys.argv[2:]
    lab = b.Lab(False)
    if what == "casa":
        lab.new_home()
        for _ in range(2):
            app = b.App(lab, with_packages(lab, a[0], os.path.abspath(a[1])))
            app.pid = inner(app.pid)
            app.js(b.CARDS)
            print(b.settle(lab.env["HOME"]))
            settle_after(app, ".page.browse .content .app-card", CHIP % (".page.browse .cats .chip", 1))
            app.js(WHEEL, ".page.browse", 6)
            time.sleep(6)
            app.close()
        shutil.rmtree(a[0], ignore_errors=True)
        shutil.copytree(lab.env["HOME"], a[0], symlinks=True)
        return
    template = None if what == "cero" else a.pop(0)
    runs = 1 if what == "reposo" else int(a.pop(0))
    out, progs = a[0], dict(x.split("=", 1) for x in a[1:])
    res, load = {n: [] for n in progs}, []
    for i in range(runs):
        for n in list(progs) if i % 2 == 0 else list(progs)[::-1]:
            calm(12)
            load.append(os.getloadavg()[0])
            with_home(lab, template) if template else lab.new_home()
            app = b.App(lab, with_packages(lab, template or os.path.join(lab.dir, "sin"), os.path.abspath(progs[n])))
            app.pid = inner(app.pid)
            if what == "uso":
                r = use(app)
            elif what == "reposo":
                r = rest(app)
            else:
                r = {"primera": app.js(b.CARDS)["at"] - app.born}
                b.settle(lab.env["HOME"])
                c = cpu(app)
                r["cpu_app"], r["cpu_web"], r["memoria"] = c["app"], c["web"], app.memory()
            app.close()
            res[n].append(r)
            json.dump({"carga": load, "resultados": res}, open(out, "w"))
    print(f"carga {min(load):.1f}-{max(load):.1f}, {runs} por programa: mediana (mínimo-máximo); ms, s de CPU y MB")
    show(res)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    main()
