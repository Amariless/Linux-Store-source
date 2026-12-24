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


STATE = {"version": 1, "broken": False, "web_only": False, "date": "2026-01-01T00:00:00Z"}
FILES = {1: archive("1"), 2: archive("2")}
GAMES = {
    101: {"title": "Juego Gratis", "slug": "juego-gratis", "min_price": 0, "text": "Una prueba que se instala y se abre."},
    102: {"title": "Juego de Pago", "slug": "juego-de-pago", "min_price": 499, "text": "Hay que comprarlo."},
    103: {"title": "Solo Windows", "slug": "solo-windows", "min_price": 0, "text": "Sin versión de Linux."},
}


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

    def game(self, i):
        g = GAMES[i]
        linux = i != 103
        return {
            "id": i, "url": f"{self.base}/autora/{g['slug']}", "title": g["title"], "short_text": g["text"], "type": "default",
            "classification": "game", "min_price": g["min_price"], "can_be_bought": True, "platforms": {"linux": "all"} if linux else {"windows": "all"},
            "user": {"id": 9, "username": "autora", "display_name": "Autora", "url": self.base}, "user_id": 9,
        }

    def upload(self, i):
        v = STATE["version"]
        return {
            "id": 1000 + v, "game_id": i, "filename": f"juego-v{v}-linux.zip", "display_name": "", "size": len(FILES[v]), "type": "default",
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
            else:
                STATE.update(broken=what == "romper", web_only=what == "sin-rss")
            return self.send(200, {"ok": True})
        if path.startswith("/@cdn/"):
            v = int(path.rsplit("/", 1)[1])
            return self.send(200, FILES[v], "application/zip", f"juego-v{v}-linux.zip")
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
                    "id": i, "title": g["title"], "price": f"${g['min_price'] / 100:.2f}", "tags": ["prueba"], "screenshots": [],
                    "authors": [{"name": "Autora", "url": self.base}], "links": {"self": f"{self.base}/autora/{g['slug']}"},
                })
            return self.send(200, f'''<html><head><meta charset="utf-8"><meta content="games/{i}" name="itch:path"/><title>{g["title"]} by Autora</title></head><body>
<h1>{g["title"]}</h1><div class="formatted_description user_formatted"><p>{g["text"]}</p></div><div class="x"></div>
<a id="bajar" style="display:block;font-size:40px" href="/@cdn/{STATE["version"]}">Download</a></body></html>''', "text/html; charset=utf-8")
        # Lo demás es la API: con clave.
        query = urllib.parse.parse_qs(self.path.partition("?")[2])
        key = (self.headers.get("Authorization") or "").replace("Bearer ", "") or query.get("api_key", [""])[0]
        if not key.startswith("prueba"):
            return self.send(403, {"errors": ["invalid key"]})
        if path == "/profile":
            return self.send(200, {"user": {"id": 7, "username": "jugadora", "display_name": "Jugadora", "url": self.base}})
        if path == "/profile/owned-keys":
            return self.send(200, {"page": 1, "per_page": 50, "owned_keys": []})
        if path == "/search/games":
            return self.send(200, {"page": 1, "per_page": 50, "games": [self.game(i) for i in GAMES]})
        if m := re.match(r"/games/(\d+)(/uploads|/download-sessions)?$", path):
            i = int(m[1])
            if i not in GAMES:
                return self.send(404, {"errors": ["invalid game"]})
            if m[2] == "/uploads":
                # Sin comprarlo, itch.io no enseña sus archivos.
                return self.send(200, {"uploads": [self.upload(i)] if i == 101 else []})
            if m[2]:
                return self.send(200, {"uuid": "00000000-0000-0000-0000-000000000001"})
            return self.send(200, {"game": self.game(i)})
        if m := re.match(r"/uploads/(\d+)(/download|/builds|/scanned-archive)?$", path):
            v = int(m[1]) - 1000
            if v not in FILES or v != STATE["version"] and not m[2]:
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
            return self.send(200, {"upload": self.upload(101)})
        return self.send(404, {"errors": ["invalid api endpoint"]})

    def cells(self):
        return "<html><body>" + "".join(
            f'''<div class="game_cell has_cover"><a href="{self.base}/autora/{g['slug']}" class="thumb_link game_link"></a><a href="{self.base}/autora/{g['slug']}" class="title game_link">{g['title']}</a>
<div class="game_text">{g['text']}</div><span class="icon {'icon-tux' if i != 103 else 'icon-windows8'}"></span></div>'''
            for i, g in GAMES.items()
        ) + "</body></html>"

    def rss(self):
        items = "".join(
            f"<item><guid>{self.base}/autora/{g['slug']}</guid><title>{g['title']} [Linux]</title><plainTitle>{g['title']}</plainTitle>"
            f"<price>${g['min_price'] / 100:.2f}</price><currency>USD</currency><link>{self.base}/autora/{g['slug']}</link>"
            f"<description><![CDATA[{g['text']}]]></description><updateDate>Tue, 22 Dec 2026 13:13:27 GMT</updateDate>"
            f"<platforms><{'linux' if i != 103 else 'windows'}>yes</{'linux' if i != 103 else 'windows'}></platforms></item>"
            for i, g in GAMES.items()
        )
        return f'<?xml version="1.0" encoding="UTF-8" ?><rss version="2.0"><channel><title>Top</title>{items}</channel></rss>'


class Server(http.server.ThreadingHTTPServer):
    def handle_error(self, request, client_address):
        pass  # butler corta las descargas que ya no quiere


if __name__ == "__main__":
    port = next((int(a) for a in sys.argv[1:] if a.isdigit()), 0)
    s = Server(("127.0.0.1", port), H)
    print(f"http://127.0.0.1:{s.server_port}", flush=True)
    s.serve_forever()
