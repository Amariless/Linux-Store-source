#!/usr/bin/env python3
"""Un itch.io de mentira, para probar butler y la app sin cuenta ni internet.

    python3 itch/pruebas/itch_falso.py [PUERTO]

Imita lo justo de https://api.itch.io (lo que pide butler), las listas RSS y el
data.json de cada juego. Escribe su dirección en la primera línea. Cualquier
clave de API que empiece por «prueba» vale; las demás se rechazan.

Para que la app lo use, en la carpeta personal de prueba:
    ~/.config/linux-store/itch.json  →  {"site": "http://127.0.0.1:PUERTO"}
probar.sh e interfaz.py lo hacen solos.

  GET /@control/actualizar   publica una versión nueva del juego gratis
  GET /@control/romper       las listas y los data.json devuelven basura
  GET /@control/sin-rss      quita los RSS y los data.json, pero no las páginas
  GET /@control/arreglar     vuelve a la normalidad
  GET /@control/comprar      «Juego de Pago» pasa a ser de la cuenta
  GET /@control/tropezar     las dos peticiones siguientes de listas fallan (503)
  GET /@control/caer         las listas fallan siempre (503)
  GET /@control/lento        las descargas tardan unos segundos
  GET /@control/buscar-X     la búsqueda por nombre falla: 503, html, otra (forma), clave
  GET /@control/peticiones   lo que se ha pedido hasta ahora
"""

import http.server
import io
import json
import re
import sys
import time
import urllib.parse
import zipfile

SCRIPT = """#!/bin/sh
# Juego de mentira: apunta lo que ve desde dentro y se queda un momento abierto.
{ echo "version=%s"; echo "home=$HOME"; echo "args=$*"; echo "casa=$(ls -A "$HOME" | tr '\\n' ' ')";
  echo "secreto=$(cat "$SECRETO_FUERA" 2>/dev/null)"; echo "dbus=$DBUS_SESSION_BUS_ADDRESS"; echo "aqui=$(pwd)"; } > "$HOME/visto.txt"
echo ok > partida.sav
sleep 2
"""


def archive(version: str) -> bytes:
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w", zipfile.ZIP_DEFLATED) as z:
        i = zipfile.ZipInfo("Juego/jugar.sh")
        i.external_attr = 0o755 << 16
        z.writestr(i, SCRIPT % version)
        z.writestr("Juego/datos.bin", bytes(range(256)) * 4096)
        z.writestr("Juego/LEEME.txt", f"version {version}\n")
    return b.getvalue()


STATE = {"version": 1, "broken": False, "web_only": False, "date": "2026-01-01T00:00:00Z", "owned": False, "stumble": 0, "slow": False, "search": ""}
SEEN = []
# 1 y 2: el gratis. 3: la demo del de pago. 4: el de pago entero.
FILES = {1: archive("1"), 2: archive("2"), 3: archive("demo"), 4: archive("entero")}
NAMES = {1: "juego-v1-linux.zip", 2: "juego-v2-linux.zip", 3: "pago-demo-linux.zip", 4: "pago-linux.zip"}
GAMES = {
    101: {"title": "Juego Gratis", "text": "Una prueba que se instala y se abre.", "tags": ["2d", "action"]},
    102: {"title": "Juego de Pago", "min_price": 499, "text": "Hay que comprarlo.", "tags": ["action", "horror"], "platforms": ["linux", "windows"]},
    103: {"title": "Solo Windows", "text": "Sin versión de Linux.", "platforms": ["windows"], "tags": ["2d"]},
    104: {"title": "Juego en Oferta", "min_price": 1000, "sale": 50, "text": "A mitad de precio.", "tags": ["horror", "puzzle"]},
    105: {"title": "Juego en la Web", "text": "Se juega en el navegador.", "platforms": ["web"], "tags": ["puzzle"]},
    106: {"title": "Precio Canadiense", "min_price": 3000, "currency": "CAD", "text": "En otra moneda.", "tags": ["action"]},
    107: {"title": "Caro Solo Windows", "min_price": 2500, "text": "De pago y sin Linux.", "platforms": ["windows"], "tags": ["horror"]},
    # Como en itch.io: uno para adultos solo sale si se pide su etiqueta.
    108: {"title": "Juego Subido", "text": "Solo para mayores.", "tags": ["adult", "puzzle"], "rating": (4.6, 31)},
} | {200 + i: {"title": f"Relleno {i}", "min_price": 1900 if i % 8 == 0 else 0, "text": "Para que haya varias páginas.", "tags": ["2d", "visual-novel"]} for i in range(1, 81)}
GAMES[101]["rating"], GAMES[102]["rating"], GAMES[104]["rating"] = (4.82, 1250), (3.1, 9), (4.0, 1)
for g in GAMES.values():
    g.setdefault("min_price", 0)
    g.setdefault("sale", 0)
    g.setdefault("currency", "USD")
    g.setdefault("platforms", ["linux"])
    g["slug"] = g["title"].lower().replace(" ", "-")
    g["now"] = g["min_price"] * (100 - g["sale"]) // 100
PLATFORMS = {"linux": ("linux", "icon-tux"), "windows": ("windows", "icon-windows8"), "osx": ("osx", "icon-apple"), "web": ("html", "web_flag"), "android": ("android", "icon-android")}
PRICES = {"free": lambda g: g["now"] == 0, "on-sale": lambda g: g["sale"], "5-dollars-or-less": lambda g: 0 < g["now"] <= 500, "15-dollars-or-less": lambda g: 0 < g["now"] <= 1500}
# (nombre, slug, cuántos): las de los juegos y muchas más, como las de verdad.
TAGS = [("2D", "2d", 9000), ("Horror", "horror", 8000), ("Action", "action", 7000), ("Puzzle", "puzzle", 6000), ("Visual Novel", "visual-novel", 5500), ("Adult", "adult", 5200)] + [(f"Etiqueta {i:03}", f"etiqueta-{i:03}", 5000 - i) for i in range(1, 701)]


class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *a):
        if "-v" in sys.argv:
            sys.stderr.write((fmt % a) + "\n")

    @property
    def base(self):
        return f"http://127.0.0.1:{self.server.server_port}"

    def send(self, code, body, kind="application/json", name=None):
        data = body if isinstance(body, bytes) else (body if isinstance(body, str) else json.dumps(body)).encode()
        rng = code == 200 and re.match(r"bytes=(\d+)-(\d*)", self.headers.get("Range") or "")
        size = len(data)
        self.send_response(206 if rng else code)
        if rng:
            a, b = int(rng[1]), int(rng[2] or size - 1)
            data = data[a : b + 1]
            self.send_header("Content-Range", f"bytes {a}-{a + len(data) - 1}/{size}")
        self.send_header("Content-Type", kind)
        self.send_header("Accept-Ranges", "bytes")
        if name:
            # butler saca de aquí la extensión, y de ella, cómo descomprimirlo.
            self.send_header("Content-Disposition", f'attachment; filename="{name}"')
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    def drip(self, data, name):
        """Lo mismo, a trocitos: unos 8 segundos."""
        m = re.match(r"bytes=(\d+)-(\d*)", self.headers.get("Range") or "")
        a, b = (int(m[1]), int(m[2] or len(data) - 1)) if m else (0, len(data) - 1)
        self.send_response(206 if m else 200)
        if m:
            self.send_header("Content-Range", f"bytes {a}-{b}/{len(data)}")
        self.send_header("Content-Type", "application/zip")
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Disposition", f'attachment; filename="{name}"')
        self.send_header("Content-Length", str(b - a + 1))
        self.end_headers()
        if self.command == "HEAD":
            return
        step = len(data) // 80 + 1
        try:
            for i in range(a, b + 1, step):
                self.wfile.write(data[i : min(i + step, b + 1)])
                time.sleep(0.1)
        except OSError:
            self.close_connection = True

    def game(self, i):
        g = GAMES[i]
        return {
            "id": i, "url": f"{self.base}/autora/{g['slug']}", "title": g["title"], "short_text": g["text"], "type": "html" if "web" in g["platforms"] else "default",
            "classification": "game", "min_price": g["min_price"], "can_be_bought": True, "platforms": {p: "all" for p in g["platforms"] if p in ("linux", "windows")},
            "user": {"id": 9, "username": "autora", "display_name": "Autora", "url": self.base}, "user_id": 9,
        } | ({"sale": {"id": 1, "rate": g["sale"], "start_date": "2026-01-01T00:00:00Z", "end_date": "2030-01-01T00:00:00Z"}} if g["sale"] else {})

    def upload(self, v):
        return {
            "id": 1000 + v, "game_id": 101 if v < 3 else 102, "filename": NAMES[v], "demo": v == 3, "display_name": "", "size": len(FILES[v]), "type": "default",
            "storage": "hosted", "platforms": {"linux": "all"}, "created_at": STATE["date"], "updated_at": STATE["date"],
        }

    def do_HEAD(self):
        self.do_GET()

    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0)
        self.rfile.read(n)
        self.do_GET()

    def do_GET(self):
        path = self.path.split("?")[0]
        if path.startswith("/@control/"):
            what = path.rsplit("/", 1)[1]
            if what == "actualizar":
                # butler solo mira lo publicado después de haberlo instalado.
                STATE.update(version=2, date=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() + 5)))
            elif what == "comprar":
                STATE.update(owned=True)
            elif what in ("tropezar", "caer"):
                STATE.update(stumble=2 if what == "tropezar" else 10**6)
            elif what == "lento":
                STATE.update(slow=True)
            elif what.startswith("buscar-"):
                STATE.update(search=what.removeprefix("buscar-"))
            elif what == "peticiones":
                return self.send(200, SEEN)
            else:
                STATE.update(stumble=0, slow=False, search="", broken=what == "romper", web_only=what == "sin-rss")
            return self.send(200, {"ok": True})
        SEEN.append(self.path)
        if path == "/":
            return self.send(200, "<html>portada</html>", "text/html")
        if path == "/tags":
            n = int(urllib.parse.parse_qs(self.path.partition("?")[2]).get("page", ["1"])[0])
            return self.send(200, self.tags(n), "text/html; charset=utf-8")
        if path.startswith("/@cdn/"):
            v = int(path.rsplit("/", 1)[1])
            if STATE["slow"]:
                return self.drip(FILES[v], NAMES[v])
            return self.send(200, FILES[v], "application/zip", NAMES[v])
        if STATE["stumble"] and re.match(r"/(games|tools)", path):
            STATE["stumble"] -= 1
            return self.send(503, "<html>ahora no</html>", "text/html")
        if path == "/autora":
            return self.send(200, self.cells([g for i, g in GAMES.items() if i < 200]), "text/html")
        if re.match(r"/(games|tools)(/[a-z]|\.xml|$)", path):
            # Como itch.io: las etiquetas van por orden, y si no, redirige a la
            # dirección buena y se pierde el número de página.
            tags = [x for x in path.removesuffix(".xml").split("/") if x.startswith("tag-")]
            if tags != sorted(tags):
                self.send_response(301)
                self.send_header("Location", self.base + path.split("/tag-")[0] + "".join(f"/{x}" for x in sorted(tags)) + (".xml" if path.endswith(".xml") else ""))
                self.send_header("Content-Length", "0")
                self.end_headers()
                return None
            # Y este género tiene otra dirección: pasa lo mismo.
            if "tag-visual-novel" in tags:
                self.send_response(301)
                self.send_header("Location", self.base + path.replace("tag-visual-novel", "genre-visual-novel"))
                self.send_header("Content-Length", "0")
                self.end_headers()
                return None
        if path.startswith("/games") and path.endswith(".xml") or path.startswith("/tools"):
            if STATE["web_only"]:
                return self.send(404, "<html>no está</html>", "text/html")
            return self.send(200, "<html>otra cosa</html>" if STATE["broken"] else self.rss(), "application/xml")
        if path.startswith("/games") and not re.match(r"/games/\d", path):
            return self.send(200, "<html>otra cosa</html>" if STATE["broken"] else self.cells(), "text/html")
        if m := re.match(r"/autora/([\w-]+)(/data.json)?$", path):
            i = next((k for k, g in GAMES.items() if g["slug"] == m[1]), None)
            if i is None:
                return self.send(404, {"errors": ["not found"]})
            if STATE["broken"]:
                return self.send(200, {"sorpresa": True} if m[2] else "<html></html>")
            g = GAMES[i]
            if m[2] and STATE["web_only"]:
                return self.send(404, {"errors": ["not found"]})
            if m[2]:
                return self.send(200, {
                    "id": i, "title": g["title"], "price": f"${g['now'] / 100:.2f}", "tags": g["tags"], **({"original_price": f"${g['min_price'] / 100:.2f}", "sale": {"rate": g["sale"]}} if g["sale"] else {}), "screenshots": [f"https://img.itch.zone/prueba/captura-{n}.png" for n in (1, 2)], "cover_image": f"https://img.itch.zone/prueba/{g['slug']}.png",
                    "authors": [{"name": "Autora", "url": self.base}], "links": {"self": f"{self.base}/autora/{g['slug']}"},
                })
            return self.send(200, f'''<html><head><meta charset="utf-8"><meta content="games/{i}" name="itch:path"/><meta property="og:image" content="https://img.itch.zone/prueba/original/{g['slug']}.png"/><title>{g["title"]} by Autora</title>{self.score(g)}</head><body>
{'<div class="content_warning_widget">Solo para mayores</div>' if "adult" in g["tags"] else ""}<h1>{g["title"]}</h1><div class="formatted_description user_formatted"><p>{g["text"]}</p></div><div class="x"></div>{self.files(i, g)}
<a id="bajar" style="display:block;font-size:40px" href="/@cdn/{STATE["version"]}">Download</a></body></html>''', "text/html; charset=utf-8")
        # Lo demás es la API: con clave.
        query = urllib.parse.parse_qs(self.path.partition("?")[2])
        key = (self.headers.get("Authorization") or "").replace("Bearer ", "") or query.get("api_key", [""])[0]
        if not key.startswith("prueba"):
            return self.send(403, {"errors": ["invalid key"]})
        if path == "/profile":
            return self.send(200, {"user": {"id": 7, "username": "jugadora", "display_name": "Jugadora de Prueba", "url": f"{self.base}/jugadora", "cover_url": "https://img.itch.zone/prueba/foto.png", "gamer": True, "developer": False}})
        if path == "/profile/owned-keys":
            return self.send(200, {"page": 1, "per_page": 50, "owned_keys": [{"id": 55, "game_id": 102, "game": self.game(102), "created_at": STATE["date"], "updated_at": STATE["date"], "downloads": 0, "owner_id": 7}] if STATE["owned"] and query.get("page", ["1"])[0] == "1" else []})
        if path == "/search/games" and STATE["search"]:
            # Un servidor torpe podría repetir la clave en su respuesta.
            return {
                "503": lambda: self.send(503, f"ahora no {key}", "text/html"),
                "html": lambda: self.send(200, f"<html>otra cosa {key}</html>", "text/html"),
                "otra": lambda: self.send(200, {"games": [{"nombre": "raro", "clave": key}], "per_page": 30}),
                "sin": lambda: self.send(200, {"resultados": [], "clave": key}),
                "clave": lambda: self.send(401, {"errors": [f"invalid key {key}"]}),
            }[STATE["search"]]()
        if path == "/search/games":
            n, q = int(query.get("page", ["1"])[0]), query.get("query", [""])[0].lower()
            return self.send(200, {"page": n, "per_page": 30, "games": [self.game(i) | {"traits": [f"p_{p}" for p in g["platforms"]]} for i, g in GAMES.items() if q in g["title"].lower()][(n - 1) * 30 : n * 30]})
        if m := re.match(r"/games/(\d+)(/uploads|/download-sessions)?$", path):
            i = int(m[1])
            if i not in GAMES:
                return self.send(404, {"errors": ["invalid game"]})
            if m[2] == "/uploads":
                # Sin comprarlo, itch.io no enseña sus archivos.
                have = [STATE["version"]] if i == 101 else [3] + [4] * ("download_key_id" in query) if i == 102 else []
                return self.send(200, {"uploads": [self.upload(v) for v in have]})
            if m[2]:
                return self.send(200, {"uuid": "00000000-0000-0000-0000-000000000001"})
            return self.send(200, {"game": self.game(i)})
        if m := re.match(r"/uploads/(\d+)(/download|/builds|/scanned-archive)?$", path):
            v = int(m[1]) - 1000
            if v not in FILES or v < 3 and v != STATE["version"] and not m[2]:
                return self.send(404, {"errors": ["invalid upload"]})
            if m[2] == "/download":
                self.send_response(302)
                self.send_header("Location", f"{self.base}/@cdn/{v}")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return None
            if m[2] == "/builds":
                return self.send(200, {"builds": []})
            if m[2]:
                return self.send(200, {"scanned_archive": {"object_type": "upload", "object_id": 1000 + v}})
            return self.send(200, {"upload": self.upload(v)})
        return self.send(404, {"errors": ["invalid api endpoint"]})

    def chosen(self):
        """Los juegos que pide la dirección, de 36 en 36."""
        path, _, q = self.path.partition("?")
        want = path.removesuffix(".xml").split("/")[2:]
        adult = any(x.endswith("-adult") for x in want)
        out = [(i, g) for i, g in GAMES.items() if ("adult" not in g["tags"] or adult) and all(
            x[9:] in g["platforms"] if x.startswith("platform-") else x.partition("-")[2] in g["tags"] if x.startswith(("tag-", "genre-")) else PRICES.get(x, lambda g: True)(g) for x in want)]
        n = int(urllib.parse.parse_qs(q).get("page", ["1"])[0])
        return [g for _, g in out[(n - 1) * 36 : n * 36]]

    def cells(self, games=None):
        return "<html><body>" + "".join(
            f'''<div class="game_cell has_cover"><a href="{self.base}/autora/{g['slug']}" class="thumb_link game_link"></a><a href="{self.base}/autora/{g['slug']}" class="title game_link">{g['title']}</a>
{f'<div class="price_value">${g["now"] / 100:.2f}</div>' if g["now"] else ''}<div class="game_text">{g['text']}</div>{f'<div class="game_rating" data-tooltip="{g["rating"][0]} average rating from {g["rating"][1]:,} total ratings"></div>' if g is GAMES[101] else ''}{"".join(f'<span class="{PLATFORMS[p][1]}"></span>' for p in g["platforms"])}</div>'''
            for g in (self.chosen() if games is None else games)
        ) + "</body></html>"

    def score(self, g):
        """La nota, como se la da a los buscadores."""
        if "rating" not in g:
            return ""
        a, n = g["rating"]
        return '<script type="application/ld+json">' + json.dumps({"@type": "Product", "name": g["title"], "aggregateRating": {"@type": "AggregateRating", "ratingValue": str(a), "ratingCount": n}}) + "</script>"

    def rss(self):
        items = "".join(
            f"<item><guid>{self.base}/autora/{g['slug']}</guid><title>{g['title']} [Linux]</title><plainTitle>{g['title']}</plainTitle>"
            f"<price>${g['now'] / 100:.2f}</price><currency>{g['currency']}</currency><link>{self.base}/autora/{g['slug']}</link>"
            + (f"<fullPrice>${g['min_price'] / 100:.2f}</fullPrice><discountpercent>{g['sale']}</discountpercent>" if g["sale"] else "")
            + f"<description><![CDATA[{g['text']}]]></description><updateDate>Tue, 22 Dec 2026 13:13:27 GMT</updateDate><imageurl>https://img.itch.zone/prueba/{g['slug']}.png</imageurl>"
            f"<platforms>{''.join(f'<{PLATFORMS[p][0]}>yes</{PLATFORMS[p][0]}>' for p in g['platforms'])}</platforms></item>"
            for g in self.chosen()
        )
        return f'<?xml version="1.0" encoding="UTF-8" ?><rss version="2.0"><channel><title>Top</title>{items}</channel></rss>'

    def files(self, i, g):
        """Los archivos de la ficha: en los de pago, la demo va en otra lista."""
        row = lambda name, p: f'<div class="upload"><strong title="{name}" class="name">{name}</strong><span class="file_size"><span>1 MB</span></span><span class="{PLATFORMS[p][1]}"></span></div>'  # noqa: E731
        if "web" in g["platforms"]:
            return '<div id="html_embed_1" class="html_embed_widget base_widget"></div>'
        out = '<div class="upload_list_widget">' + "".join(row(f"{g['slug']}-{p}.zip", p) for p in g["platforms"]) + "</div>"
        return out + ('<div class="uploads for_demo"><div class="upload_list_widget">' + row(NAMES[3], "linux") + "</div></div>" if i == 102 else "")

    def tags(self, n):
        cells = "".join(f'<div class="tag_cell"><a class="tag_title" href="/games/tag-{s}">{t}</a><strong>{c} projects</strong></div>' for t, s, c in TAGS[(n - 1) * 40 : n * 40])
        options = "".join(f'<option value="/games/tag-{s}">{t}</option>' for t, s, _ in sorted(TAGS))
        return f'<html><body><select class="tag_selector">{options}</select>{cells}</body></html>'


class Server(http.server.ThreadingHTTPServer):
    def handle_error(self, request, client_address):
        pass  # butler corta las descargas que ya no quiere


if __name__ == "__main__":
    port = next((int(a) for a in sys.argv[1:] if a.isdigit()), 0)
    s = Server(("127.0.0.1", port), H)
    print(f"http://127.0.0.1:{s.server_port}", flush=True)
    s.serve_forever()
