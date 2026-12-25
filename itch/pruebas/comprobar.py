#!/usr/bin/env python3
"""¿Sigue itch.io como lo espera Linux Store? Lo mira en el servicio de verdad,
sin cuenta, y dice qué ha cambiado y qué archivo hay que tocar.

    python3 itch/pruebas/comprobar.py            todo menos descargar butler
    python3 itch/pruebas/comprobar.py --butler   además baja el butler probado y
                                                 el último, y mira que contesten
                                                 a todo lo que se les pide; si
                                                 hay uno instalado, también ese
    python3 itch/pruebas/comprobar.py --sumas VERSIÓN
                                                 lo que hay que poner en
                                                 itch.json para usar otro butler
    python3 itch/pruebas/comprobar.py --sitio    la dirección que se mira

Sale con 1 si algo no está como debe. Solo usa la biblioteca de Python. Como la
app, tiene en cuenta ~/.config/linux-store/itch.json si existe.
"""

import hashlib
import io
import json
import os
import pathlib
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET
import zipfile


def folder(var, default):
    return pathlib.Path(os.environ.get(var) or pathlib.Path.home() / default, "linux-store")


def merge(a, b):
    return {**a, **{k: merge(a.get(k), v) for k, v in b.items()}} if isinstance(a, dict) and isinstance(b, dict) else b


C = json.loads((pathlib.Path(__file__).resolve().parents[1] / "itch.json").read_text())
OWN = folder("XDG_CONFIG_HOME", ".config") / "itch.json"
if OWN.is_file():
    C = merge(C, json.loads(OWN.read_text()))
SITE, B, MARKS = C["site"], C["butler"], C["marks"]
bad = 0


def get(url):
    time.sleep(0.4)  # sin prisas: es el servidor de otros
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "LinuxStore/1.4.0"}), timeout=30) as r:
        return r.read()


def check(what, f, fix):
    global bad
    try:
        print(f"bien  {what}: {f()}")
    except Exception as e:  # noqa: BLE001
        bad += 1
        print(f"MAL   {what}: {type(e).__name__}: {e}\n        → {fix}")


first = {}


def game():
    assert "url" in first, "ninguna lista da un juego con el que probar"
    return first["url"].rstrip("/")


def rss(path, tag="", where="platform-linux"):
    items = ET.fromstring(get(f"{SITE}/{path}/{where}{tag}.xml?page=1")).findall(".//item")
    assert items, "la lista está vacía"
    # No todos los juegos traen todo: basta con que lo traiga alguno.
    for part in ("plainTitle", "link", "imageurl", "price", "currency", f"platforms/{'linux' if where == 'platform-linux' else '*'}"):
        assert any(i.find(part) is not None for i in items), f"falta <{part}>"
    links = [i.find("link").text for i in items]
    everything = path == "games" and not tag and where == "platform-linux"
    if everything:
        first["all"] = links
    # Un filtro que ya no existe no da error: itch.io contesta con la lista de siempre.
    assert everything or links != first.get("all"), "itch.io ya no conoce este filtro: devuelve la lista sin filtrar"
    first.setdefault("url", links[0])
    return f"{len(items)} juegos"


def tags():
    """Todas las etiquetas: el desplegable y, por orden de uso, las de la página."""
    t = get(f"{SITE}/tags").decode()
    all_ = re.findall(r'<option value="([^"]+)"', t.partition(MARKS["tags"])[2].partition("</select>")[0])
    used = t.count(MARKS["tag"])
    assert len(all_) > 700 and used > 20, f"{len(all_)} en el desplegable y {used} en la página"
    return f"{len(all_)}, y {used} por página"


def data():
    v = json.loads(get(game() + "/data.json"))
    for k in ("id", "title", "authors", "cover_image"):
        assert k in v, f"falta «{k}»"
    return f"{v['title']}, número {v['id']}"


def page():
    t = get(game()).decode()
    lost = [MARKS[k] for k in ("description", "files", "file", "info") if MARKS[k] not in t]
    assert not lost, f"ya no salen {lost}"
    return "descripción y archivos en su sitio"


def cells():
    t = get(f"{SITE}/games/platform-linux?page=1").decode()
    n = t.count(MARKS["cell"])
    lost = [MARKS[k] for k in ("cell_title", "cell_text", "linux") if MARKS[k] not in t]
    assert n and not lost, f"{n} juegos; ya no salen {lost}"
    return f"{n} juegos en la página"


def ratings():
    """La nota: en la lista de mejor valorados y en la página de cada juego."""
    t = get(f"{SITE}/games/top-rated").decode()
    assert re.search(re.escape(MARKS["rating"]) + r"[^>]*\d[^>]*\d", t), f"ya no sale «{MARKS['rating']}» en la lista"
    t = get("https://supertuxkart.itch.io/supertuxkart").decode()
    v = [json.loads(x.split("</script>")[0]) for x in t.split('application/ld+json">')[1:]]
    r = next((x["aggregateRating"] for x in v if "aggregateRating" in x), None)
    assert r and float(r["ratingValue"]) <= 5 and int(r["ratingCount"]) > 0, "la página de un juego ya no la lleva"
    return f"SuperTuxKart, {float(r['ratingValue']):.1f} de {r['ratingCount']}"


def adult():
    """Lo que es para adultos sale solo si se pide, y su página lo avisa."""
    links = lambda u: [i.find("link").text for i in ET.fromstring(get(u)).findall(".//item")]  # noqa: E731
    v = links(f"{SITE}/games/tag-{C['adult_tags'][0]}.xml")
    assert v, "la lista está vacía"
    both = set(v) & set(links(f"{SITE}/games.xml"))
    assert not both, f"salen sin pedirlos: {len(both)}"
    assert MARKS["adult"] in get(v[0]).decode(), f"su página ya no lleva «{MARKS['adult']}»"
    return "aparte, y con su aviso"


def basic():
    # Un juego fijo: si falla la lista, esto se tiene que poder mirar igual.
    t = get(first.get("url") or "https://supertuxkart.itch.io/supertuxkart").decode()
    assert re.search(re.escape(MARKS["id"]) + r"\d+\"", t) and "<title" in t, "ya no salen el número o el título"
    return "número y título en su sitio"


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
        if isinstance(z, pathlib.Path):
            shutil.copytree(z, d, dirs_exist_ok=True)
        else:
            zipfile.ZipFile(io.BytesIO(z)).extractall(d)
        exe = pathlib.Path(d, "butler")
        exe.chmod(0o755)
        p = subprocess.Popen([exe, "daemon", "--json", "--transport", "tcp", "--keep-alive", "--dbpath", f"{d}/db"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env={"HOME": d, "PATH": "/var/empty"})
        try:
            m = None
            for line in p.stdout:
                m = json.loads(line)
                if m.get("type") == "butlerd/listen-notification":
                    break
            assert m and "tcp" in m, "no arranca"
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


if "--sitio" in sys.argv:
    print(SITE)
    sys.exit()
if len(sys.argv) > 2 and sys.argv[1] == "--sumas":
    print(json.dumps({"version": sys.argv[2], "sha256": {a: hashlib.sha256(butler_zip(a, sys.argv[2])).hexdigest() for a in B["sha256"]}}, indent=2))
    sys.exit()

for o in C["orders"]:
    check(f"lista «{o or 'populares'}»", lambda: rss("/".join(filter(None, ["games", o]))), "itch.json → orders; si falla en todas, itch/rust/web.rs (list_url y parse_rss)")
for p in filter(None, C["prices"]):
    check(f"precio «{p}»", lambda: rss(f"games/{p}"), "itch.json → prices")
for name, where in C["platforms"][1:]:
    check(f"plataforma «{name}»", lambda: rss("games", where=where), "itch.json → platforms")
# Un género, uno que solo existe como etiqueta y dos a la vez (por orden).
for g in ("action", "card-game", "local-multiplayer", "2d/tag-horror"):
    check(f"género «{g}»", lambda: rss("games", f"/tag-{g}"), "itch/rust/web.rs (list_url)")
check("todos los géneros", tags, "itch.json → marks → tags y tag, o parse_all_tags y parse_tag_page en itch/rust/web.rs. Mientras, valen los que trae la app (itch/etiquetas.json)")
check("herramientas", lambda: rss("tools"), "itch/rust/web.rs (list_url)")
check("data.json de un juego", data, "itch/rust/web.rs (parse_data)")
check("página de un juego", page, "itch/rust/web.rs (parse_page). Sin esto la ficha sale sin descripción, pero se puede instalar")
check("reserva de las listas", cells, "itch.json → marks (cell…), o parse_cells en itch/rust/web.rs. Solo se usa si falla el RSS")
check("reserva de las páginas", basic, "itch.json → marks → id, o parse_basic en itch/rust/web.rs. Solo se usa si falla data.json")
check("notas", ratings, "itch.json → marks → rating, o cell_rating y rating en itch/rust/web.rs. Mientras, las tarjetas salen sin nota")
check("juegos para adultos", adult, "itch.json → adult_tags y marks → adult. IMPORTANTE: si salen sin pedirlos, las portadas ya no se tapan en las listas (itch/rust/web.rs, list)")
check("último butler", latest, "itch.json → butler.base, o itch/rust/butler.rs (latest)")
if "--butler" in sys.argv:
    arch = {"x86_64": "linux-amd64", "aarch64": "linux-arm64"}[platform.machine()]

    def tested():
        z = butler_zip(arch, B["version"])
        assert hashlib.sha256(z).hexdigest() == B["sha256"][arch], "no es el mismo archivo que se probó: NO cambies la suma sin averiguar por qué"
        return f"{B['version']} es el mismo archivo y {speaks(z)}"

    mine = folder("XDG_DATA_HOME", ".local/share") / "itch/butler"
    if (mine / "en-uso").is_file():
        check("butler instalado", lambda: f"{(v := (mine / 'en-uso').read_text().strip())} {speaks(mine / v)}", "borra esa carpeta de ~/.local/share/linux-store/itch/butler: la app lo vuelve a bajar")
    check("butler probado", tested, "si ya no está para descargar, pon otro: --sumas VERSIÓN")
    check("butler más nuevo", lambda: f"{(v := latest())} {speaks(butler_zip(arch, v))}", "itch/rust/mod.rs: el método que ya no exista ha cambiado de nombre o de parámetros (docs.itch.ovh/butlerd)")
print("\nTodo como debe." if not bad else f"\n{bad} cosas han cambiado.")
sys.exit(bool(bad))
