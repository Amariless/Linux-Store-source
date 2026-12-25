"""Pasos comunes para probar la app de verdad sin tocar nada tuyo: abre el
programa en la pantalla invisible de benchmark.py, con una carpeta personal de
prueba, y pulsa, lee y hace capturas. Lo usa scripts/prueba-interfaz.py."""
import base64
import hashlib
import json
import pathlib
import struct
import subprocess
import sys
import time
import urllib.request
import zlib

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from benchmark import App, Lab  # noqa: E402,F401


class Steps:
    def __init__(self, lab, binary, out=None):
        self.lab, self.binary, self.count = lab, binary, 0
        self.out = pathlib.Path(out) if out else None
        if self.out:
            self.out.mkdir(parents=True, exist_ok=True)
        self.app = None

    def open(self):
        self.app = App(self.lab, self.binary)
        self.js("await until(() => document.querySelector('.tabs button') && !document.querySelector('#splash:not(.out)')); return 1;")

    def close(self):
        if self.app:
            self.app.close()
        self.app = None

    def js(self, code, *args):
        return self.app.js(code, *args)

    def shot(self, name):
        self.count += 1
        if self.out:
            time.sleep(0.45)
            with urllib.request.urlopen(f"{self.app.url}/{self.app.id}/screenshot") as r:
                (self.out / f"{self.count:02}-{name}.png").write_bytes(base64.b64decode(json.load(r)["value"]))

    def text(self):
        return self.js("return document.body.innerText;")

    def fail(self, why):
        self.shot("fallo")
        raise SystemExit(f"MAL: {why}. En la página:\n{self.text()[-1800:]}")

    def see(self, what, secs=20):
        end = time.time() + secs
        while what not in self.text():
            if time.time() > end:
                self.fail(f"no sale «{what}»")
            time.sleep(0.1)
        print("bien:", what.replace("\n", " "))

    def gone(self, what, secs=10):
        end = time.time() + secs
        while what in self.text():
            if time.time() > end:
                self.fail(f"sigue saliendo «{what}»")
            time.sleep(0.1)
        print("bien: ya no sale", what)

    def click(self, label, within="body", last=False):
        ok = self.js(
            """const all = [...document.querySelectorAll(arguments[1])].flatMap((r) => [...r.querySelectorAll("button, label, summary")]).filter((b) => b.offsetParent !== null && !b.disabled);
            const name = (b) => b.getAttribute("aria-label") ?? b.innerText.trim();
            const hit = all.filter((b) => b.innerText.trim() === arguments[0] || name(b) === arguments[0]);
            const some = hit.length ? hit : all.filter((b) => b.innerText.includes(arguments[0]));
            const b = arguments[2] ? some.at(-1) : some[0];
            if (b) b.click();
            await new Promise((r) => setTimeout(r, 350));
            return !!b;""",
            label, within, last,
        )
        if not ok:
            self.fail(f"no hay ningún botón «{label}»")

    def key(self, key):
        self.js("""(document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", { key: arguments[0], bubbles: true, cancelable: true })); await new Promise((r) => setTimeout(r, 400)); return 1;""", key)

    def fill(self, selector, value):
        self.js("""const i = document.querySelector(arguments[0]); i.focus(); i.value = arguments[1]; for (const e of ["input", "change"]) i.dispatchEvent(new Event(e, { bubbles: true })); await new Promise((r) => setTimeout(r, 350)); return 1;""", selector, value)


def picture(w, h, color):
    """Un PNG liso."""
    chunk = lambda k, d: struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))  # noqa: E731
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress((b"\0" + bytes(color) * w) * h)) + chunk(b"IEND", b"")


def keep_pictures(lab, urls):
    """Deja en la caché de la app imágenes de {dirección: (ancho, alto)}, como
    si ya las hubiera bajado."""
    d = pathlib.Path(lab.env["HOME"]) / ".cache/linux-store/media"
    d.mkdir(parents=True, exist_ok=True)
    for n, (u, (w, h)) in enumerate(urls.items()):
        (d / hashlib.sha1(u.encode()).hexdigest()).write_bytes(picture(w, h, (60 + n * 37 % 160, 90 + n * 61 % 140, 200 - n * 29 % 150)))


def fake_browser(lab):
    """Un navegador de mentira en la carpeta de prueba: apunta lo que se abre."""
    home = pathlib.Path(lab.env["HOME"])
    log = home / "abierto.txt"
    prog = home / "navegador.sh"
    prog.write_text(f'#!/bin/sh\necho "$1" >> "{log}"\n')
    prog.chmod(0o755)
    apps = home / ".local/share/applications"
    apps.mkdir(parents=True, exist_ok=True)
    (apps / "navegador-de-prueba.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Navegador de prueba\nExec={prog} %u\nMimeType=x-scheme-handler/http;x-scheme-handler/https;inode/directory;\n")
    (home / ".config/mimeapps.list").write_text("[Default Applications]\nx-scheme-handler/http=navegador-de-prueba.desktop\nx-scheme-handler/https=navegador-de-prueba.desktop\ninode/directory=navegador-de-prueba.desktop\n")
    lab.env["BROWSER"] = str(prog)

    def opened(what, secs=10):
        lab.wait(lambda: log.exists() and what in log.read_text(), f"que se abra «{what}» en el navegador", secs)
        print("bien: abre", what)

    return opened


def fake_itch(conf):
    """El itch.io de mentira, y la app apuntando a él."""
    p = subprocess.Popen([sys.executable, ROOT / "itch/pruebas/itch_falso.py"], stdout=subprocess.PIPE, text=True)
    site = p.stdout.readline().strip()
    (conf / "itch.json").write_text(json.dumps({"site": site}))
    return p, site


def fake_flatpak(lab, binary, apps, secs=3):
    """La app con un flatpak de mentira en el sitio del de verdad, para poder
    pulsar «Actualizar» sin cambiar nada del equipo. `apps` es {id: nombre}.
    Devuelve el programa que hay que abrir y una función con lo que se ha
    actualizado: una lista de argumentos por proceso. pkexec tampoco está."""
    d = pathlib.Path(lab.env["HOME"]) / "flatpak-de-mentira"
    d.mkdir()
    (d / "pendientes").write_text("".join(f"{i}\t{n}\n" for i, n in apps.items()))
    (d / "hecho").write_text("")
    prog = d / "flatpak"
    prog.write_text(f"""#!{sys.executable}
import pathlib, sys, time
d, a = pathlib.Path({str(d)!r}), sys.argv[1:]
apps = dict(l.split("\\t") for l in (d / "pendientes").read_text().splitlines())
row = lambda c, i, n: {{"application": i, "name": n, "version": "1.0", "installation": "user", "origin": "flathub", "size": "10 MB", "download-size": "1 MB"}}.get(c, "")
cols = next((x.split("=")[1].split(",") for x in a if x.startswith("--columns=")), [])
if a[:1] == ["list"] and "--app" in a:
    print("\\n".join("\\t".join(row(c, i, n) for c in cols) for i, n in {apps!r}.items()))
elif a[:1] == ["remote-ls"] and "--user" in a and a[-1] == "flathub":
    print("\\n".join("\\t".join("2.0" if c == "version" else row(c, i, n) for c in cols) for i, n in apps.items()))
elif a[:1] == ["update"]:
    with open(d / "hecho", "a") as f:
        f.write(" ".join(a) + "\\n")
    time.sleep({secs})
    names = a[a.index("--") + 1 :] if "--" in a else list(apps)
    (d / "pendientes").write_text("".join(f"{{i}}\\t{{n}}\\n" for i, n in apps.items() if i not in names))
""")
    prog.chmod(0o755)
    run = d / "linux-store"
    run.write_text(f"""#!/bin/sh
exec bwrap --dev-bind / / --ro-bind "{prog}" /usr/bin/flatpak --ro-bind /usr/bin/false /usr/bin/pkexec -- "{binary}" "$@"
""")
    run.chmod(0o755)
    return str(run), lambda: (d / "hecho").read_text().splitlines()
