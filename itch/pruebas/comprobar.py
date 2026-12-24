#!/usr/bin/env python3
"""¿Sigue itch.io como lo espera Linux Store? Lo mira en el servicio de verdad,
sin cuenta, y dice qué ha cambiado y qué archivo hay que tocar.

    python3 itch/pruebas/comprobar.py            todo menos descargar butler
    python3 itch/pruebas/comprobar.py --butler   además baja el butler probado y
                                                 el último, y mira que contesten
                                                 a todo lo que se les pide
    python3 itch/pruebas/comprobar.py --sumas VERSIÓN
                                                 lo que hay que poner en
                                                 itch.json para usar otro butler

Sale con 1 si algo no está como debe. Solo usa la biblioteca de Python.
"""

import hashlib
import io
import json
import pathlib
import platform
import re
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET
import zipfile

C = json.loads((pathlib.Path(__file__).resolve().parents[1] / "itch.json").read_text())
SITE, B = C["site"], C["butler"]
bad = 0


def get(url):
    time.sleep(0.4)  # sin prisas: es el servidor de otros
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0 linux-store-check"}), timeout=30) as r:
        return r.read()


def check(what, f, fix):
    global bad
    try:
        print(f"bien  {what}: {f()}")
    except Exception as e:  # noqa: BLE001
        bad += 1
        print(f"MAL   {what}: {type(e).__name__}: {e}\n        → {fix}")


first = {}


def rss(path):
    items = ET.fromstring(get(f"{SITE}/{path}/platform-linux.xml?page=1")).findall(".//item")
    assert items, "la lista está vacía"
    # No todos los juegos traen todo: basta con que lo traiga alguno.
    for tag in ("plainTitle", "link", "imageurl", "price", "platforms/linux"):
        assert any(i.find(tag) is not None for i in items), f"falta <{tag}>"
    first.setdefault("url", items[0].find("link").text)
    return f"{len(items)} juegos"


def data():
    v = json.loads(get(first["url"].rstrip("/") + "/data.json"))
    for k in ("id", "title", "authors", "cover_image"):
        assert k in v, f"falta «{k}»"
    return f"{v['title']}, número {v['id']}"


def page():
    t = get(first["url"]).decode()
    lost = [k for k in ("formatted_description", "upload_list_widget", 'class="upload"', "game_info_panel_widget") if k not in t]
    assert not lost, f"ya no salen {lost}"
    return "descripción y archivos en su sitio"


def butler_zip(arch, version):
    return get(f"{B['base']}/{arch}/{version}/archive/default")


def latest():
    v = get(f"{B['base']}/linux-amd64/LATEST").decode().strip()
    assert re.fullmatch(r"\d+\.\d+\.\d+", v), v[:80]
    return v


def speaks(z):
    """Arranca ese butler en una carpeta aparte y le pregunta por cada método.
    -32601 es «no existe»; cualquier otra respuesta vale."""
    import socket

    with tempfile.TemporaryDirectory() as d:
        zipfile.ZipFile(io.BytesIO(z)).extractall(d)
        exe = pathlib.Path(d, "butler")
        exe.chmod(0o755)
        p = subprocess.Popen([exe, "daemon", "--json", "--transport", "tcp", "--keep-alive", "--dbpath", f"{d}/db"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env={"HOME": d, "PATH": "/var/empty"})
        try:
            for line in p.stdout:
                m = json.loads(line)
                if m.get("type") == "butlerd/listen-notification":
                    break
            host, port = m["tcp"]["address"].rsplit(":", 1)
            s = socket.create_connection((host, int(port)), 10)
            s.settimeout(20)
            f = s.makefile("rw", encoding="utf-8", newline="\n")

            def call(i, method, params):
                f.write(json.dumps({"jsonrpc": "2.0", "id": i, "method": method, "params": params}) + "\n")
                f.flush()
                while (r := json.loads(f.readline())).get("id") != i or "method" in r:
                    pass
                return r

            assert "result" in call(1, "Meta.Authenticate", {"secret": m["secret"]}), "no acepta la contraseña que da él mismo"
            gone = [k for i, k in enumerate(B["methods"], 2) if (call(i, k, {}).get("error") or {}).get("code") == -32601]
            assert not gone, f"ya no tiene {gone}"
        finally:
            p.kill()
            p.wait()
    return f"contesta a los {len(B['methods'])} métodos"


if len(sys.argv) > 2 and sys.argv[1] == "--sumas":
    print(json.dumps({"version": sys.argv[2], "sha256": {a: hashlib.sha256(butler_zip(a, sys.argv[2])).hexdigest() for a in B["sha256"]}}, indent=2))
    sys.exit()

for o in C["orders"]:
    check(f"lista «{o or 'populares'}»", lambda: rss("/".join(filter(None, ["games", o]))), "itch.json → orders; si falla en todas, itch/rust/web.rs (list_url y parse_rss)")
for p in filter(None, C["prices"]):
    check(f"precio «{p}»", lambda: rss(f"games/{p}"), "itch.json → prices")
for g in C["genres"]:
    check(f"género «{g}»", lambda: rss(f"games/genre-{g}"), "itch.json → genres")
check("herramientas", lambda: rss("tools"), "itch/rust/web.rs (list_url)")
check("data.json de un juego", data, "itch/rust/web.rs (parse_data)")
check("página de un juego", page, "itch/rust/web.rs (parse_page). Sin esto la ficha sale sin descripción, pero se puede instalar")
check("último butler", latest, "itch.json → butler.base, o itch/rust/butler.rs (latest)")
if "--butler" in sys.argv:
    arch = {"x86_64": "linux-amd64", "aarch64": "linux-arm64"}[platform.machine()]

    def tested():
        z = butler_zip(arch, B["version"])
        assert hashlib.sha256(z).hexdigest() == B["sha256"][arch], "no es el mismo archivo que se probó: NO cambies la suma sin averiguar por qué"
        return f"{B['version']} es el mismo archivo y {speaks(z)}"

    check("butler probado", tested, "si ya no está para descargar, pon otro: --sumas VERSIÓN")
    check("butler más nuevo", lambda: f"{(v := latest())} {speaks(butler_zip(arch, v))}", "itch/rust/mod.rs: el método que ya no exista ha cambiado de nombre o de parámetros (docs.itch.ovh/butlerd)")
print("\nTodo como debe." if not bad else f"\n{bad} cosas han cambiado.")
sys.exit(bool(bad))
