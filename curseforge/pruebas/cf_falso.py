#!/usr/bin/env python3
"""Un CurseForge de mentira, para probar la app sin clave ni internet.

    python3 curseforge/pruebas/cf_falso.py [PUERTO]

Imita lo justo de https://docs.curseforge.com/rest-api/. Escribe su dirección en
la primera línea. Cualquier clave que empiece por «clave-de-prueba» vale.

Para que la app lo use, en la carpeta personal de prueba:
    ~/.config/linux-store/curseforge.json  →  {"api": "http://127.0.0.1:PUERTO"}
probar.sh e interfaz.py lo hacen solos.

GET /@control/X cambia cómo contesta a partir de ahí:
  arreglar                       con normalidad
  romper vacio cortar html tipos gigante redirigir 500 403 429 colgar cerrar
                                 cada consulta falla de esa manera
  archivo-cambiado archivo-cortado archivo-largo archivo-fuera archivo-500
                                 solo fallan las descargas
GET /@control/cuenta             cuántas consultas ha recibido
"""

import hashlib
import http.server
import json
import os
import sys
import threading
import time
import urllib.parse

MODE = {"how": "arreglar", "hits": 0}


def content(i):
    return (f"archivo {i}\n" * 40000).encode()


# El icono del primer mod, para probar que se amplía.
LOGO = os.environ.get("CF_LOGO")


class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    @property
    def base(self):
        return f"http://127.0.0.1:{self.server.server_port}"

    def file(self, i, mod, name, version, **k):
        b = content(i)
        return {
            "id": i, "gameId": 432, "modId": mod, "isAvailable": True, "displayName": name, "fileName": f"{name}.jar", "releaseType": 1, "fileStatus": 4,
            "hashes": [{"value": hashlib.sha1(b).hexdigest(), "algo": 1}, {"value": hashlib.md5(b).hexdigest(), "algo": 2}],
            "fileDate": f"2026-0{version}-01T00:00:00Z", "fileLength": len(b), "downloadCount": 10, "downloadUrl": f"{self.base}/@files/{i}",
            "gameVersions": ["1.20.1", "Fabric"], "dependencies": [], "isEarlyAccessContent": False, **k,
        }

    def files(self, mod):
        if mod == 1:
            return [self.file(1001, 1, "prueba-1.0", 1), self.file(1002, 1, "prueba-1.1", 2, dependencies=[{"modId": 3, "relationType": 3}])]
        if mod == 2:
            return [self.file(2001, 2, "cerrado-1.0", 1, downloadUrl=None)]
        return [self.file(mod * 1000 + 1, mod, f"mod-{mod}", 1)]

    def mod(self, i):
        name = {1: "Mod de prueba", 2: "Mod cerrado", 3: "Biblioteca común"}.get(i, f"Mod número {i}")
        return {
            "id": i, "gameId": 432, "classId": 6, "name": name, "slug": f"mod-{i}", "summary": f"Resumen del mod {i}.", "downloadCount": 1000 * i,
            "links": {"websiteUrl": f"https://www.curseforge.com/minecraft/mc-mods/mod-{i}"}, "categories": [{"id": 1, "name": "Tecnología"}],
            "authors": [{"id": 1, "name": "Autora"}] + ([{"id": 7, "name": "Otra persona"}] if i == 1 else []), "logo": {"url": LOGO, "thumbnailUrl": LOGO} if LOGO and i == 1 else None, "screenshots": [], "latestFiles": self.files(i)[-1:],
            "dateModified": "2026-02-01T00:00:00Z", "allowModDistribution": i != 2,
        }

    def send(self, code, body, kind="application/json", cut=0, **headers):
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data) + cut))
        for k, v in headers.items():
            self.send_header(k.replace("_", "-"), v)
        self.end_headers()
        self.wfile.write(data)
        if cut:
            self.close_connection = True

    def do_POST(self):
        self.answer(json.loads(self.rfile.read(int(self.headers.get("Content-Length") or 0)) or b"{}"))

    def do_GET(self):
        self.answer({})

    def answer(self, body):
        path, _, q = self.path.partition("?")
        q = {k: v[0] for k, v in urllib.parse.parse_qs(q).items()}
        how = MODE["how"]
        if path == "/@control/cuenta":
            return self.send(200, {"n": MODE["hits"]})
        if path.startswith("/@control/"):
            MODE["how"] = path.rsplit("/", 1)[1]
            return self.send(200, {})
        MODE["hits"] += 1
        if path.startswith("/@files/"):
            # La clave no puede llegar aquí.
            if self.headers.get("x-api-key"):
                return self.send(500, b"clave filtrada")
            b = content(int(path.rsplit("/", 1)[1]))
            if how == "archivo-cambiado":
                b = b"X" + b[1:]
            if how == "archivo-largo":
                b += b"mas"
            if how == "archivo-500":
                return self.send(500, b"")
            if how == "archivo-fuera":
                return self.send(302, b"", Location="https://example.org/a.jar")
            if how == "archivo-cortado":
                return self.send(200, b[: len(b) // 2], "application/octet-stream", cut=len(b) // 2)
            return self.send(200, b, "application/octet-stream")
        if not (self.headers.get("x-api-key") or "").startswith("clave-de-prueba"):
            return self.send(403, b"")
        good = self.api(path, q, body)
        if how == "romper":
            return self.send(200, {"sorpresa": True})
        if how == "vacio":
            return self.send(200, b"")
        if how == "html":
            return self.send(200, b"<html>mantenimiento</html>", "text/html")
        if how == "cortar":
            b = json.dumps(good).encode()
            return self.send(200, b[: len(b) // 2])
        if how == "tipos":
            return self.send(200, {"data": [{"id": "uno", "name": 7, "gameId": None}, None, 3]})
        if how == "gigante":
            self.send_response(200)
            self.end_headers()
            self.close_connection = True
            try:
                for _ in range(64):
                    self.wfile.write(b" " * 1024 * 1024)
            except OSError:
                pass
            return
        if how == "redirigir":
            return self.send(302, b"", Location=f"{self.base}/@files/1")
        if how in ("500", "403"):
            return self.send(int(how), b"")
        if how == "429":
            return self.send(429, b"", Retry_After="2")
        if how == "colgar":
            # Gotea sin acabar nunca.
            self.send_response(200)
            self.end_headers()
            self.close_connection = True
            try:
                while MODE["how"] == "colgar":
                    self.wfile.write(b" ")
                    time.sleep(0.5)
            except OSError:
                pass
            return
        if how == "cerrar":
            self.close_connection = True
            return self.connection.close()
        return self.send(*(good if isinstance(good, tuple) else (200, good)))

    def api(self, path, q, body):
        n = [int(x) for x in path.split("/") if x.isdigit()]
        page = lambda total, count: {"index": int(q.get("index", 0)), "pageSize": 50, "resultCount": count, "totalCount": total}
        if path == "/v1/games":
            g = [{"id": 432, "name": "Minecraft"}, {"id": 1, "name": "World of Warcraft"}]
            return {"data": g, "pagination": page(2, 2)}
        if path == "/v1/categories":
            return {"data": [{"id": 6, "name": "Mods", "isClass": True}, {"id": 12, "name": "Resource Packs", "isClass": True}, {"id": 1, "name": "Tecnología", "isClass": False}]}
        if path == "/v1/mods/search":
            text = q.get("searchFilter", "")
            if text:
                ids = [1] if "prueba" in text.lower() else []
                return {"data": [self.mod(i) for i in ids], "pagination": page(len(ids), len(ids))}
            if q.get("authorId", "") not in ("", "0"):
                ids = {"7": [1, 3]}.get(q["authorId"], range(1, 6))
                return {"data": [self.mod(i) for i in ids], "pagination": page(len(ids), len(ids))}
            i, s = int(q["index"]), int(q["pageSize"])
            ids = range(i + 1, min(i + s, 65) + 1)
            return {"data": [self.mod(i) for i in ids], "pagination": page(65, len(ids))}
        if path == "/v1/mods":
            return {"data": [self.mod(i) for i in body["modIds"]]}
        if path == "/v1/mods/files":
            return {"data": [f for i in body["fileIds"] for f in self.files(i // 1000) if f["id"] == i]}
        if path.endswith("/description"):
            return {"data": f"<h2>Qué hace</h2><p>Descripción <b>larga</b> del mod {n[0]}. <a href='https://example.org/'>Más</a></p><script>alert(1)</script><img src='https://example.org/espia.png'>"}
        if path.endswith("/files"):
            f = self.files(n[0])
            return {"data": f, "pagination": page(len(f), len(f))}
        if "/files/" in path:
            f = [f for f in self.files(n[0]) if f["id"] == n[1]]
            return {"data": f[0]} if f else (404, b"")
        if path.startswith("/v1/mods/"):
            return {"data": self.mod(n[0])}
        return 404, b""


class S(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, *a):
        pass


if __name__ == "__main__":
    s = S(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 0), H)
    print(f"http://127.0.0.1:{s.server_port}", flush=True)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    try:
        threading.Event().wait()
    except KeyboardInterrupt:
        pass
