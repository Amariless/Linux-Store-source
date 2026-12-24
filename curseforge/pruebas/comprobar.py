#!/usr/bin/env python3
"""¿Sigue CurseForge como lo espera Linux Store? Lo mira en el servicio de
verdad y dice qué ha cambiado y qué hay que tocar.

    python3 curseforge/pruebas/comprobar.py              sin clave: que la API
                                                         contesta y que su
                                                         documentación dice lo
                                                         mismo que usamos
    python3 curseforge/pruebas/comprobar.py --mi-clave   además pide de verdad
                                                         cada cosa, con la clave
                                                         que hayas puesto en
                                                         Ajustes

La clave solo se envía a la API y no se escribe en ningún sitio. Sale con 1 si
algo no está como debe. Solo usa la biblioteca de Python.
"""

import json
import os
import pathlib
import re
import sys
import time
import urllib.error
import urllib.request

C = json.loads((pathlib.Path(__file__).resolve().parents[1] / "curseforge.json").read_text())
CONF = pathlib.Path(os.environ.get("XDG_CONFIG_HOME") or pathlib.Path.home() / ".config", "linux-store")
if (CONF / "curseforge.json").is_file():
    own = json.loads((CONF / "curseforge.json").read_text())
    C = {**C, **own, "paths": {**C["paths"], **own.get("paths", {})}}
DOCS = "https://docs.curseforge.com/rest-api/"
bad = 0


class Stay(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a):
        return None  # la clave no se va a otro sitio


def get(url, key=None, body=None):
    time.sleep(0.4)  # sin prisas: es el servidor de otros
    h = {"User-Agent": "LinuxStore/1.4.0", "Accept": "application/json" if url.startswith(C["api"]) else "text/html"}
    if key:
        h["x-api-key"] = key
    if body is not None:
        h["Content-Type"] = "application/json"
        body = json.dumps(body).encode()
    opener = urllib.request.build_opener(Stay) if key else urllib.request.build_opener()
    with opener.open(urllib.request.Request(url, body, h), timeout=30) as r:
        return r.read()


def check(what, f, fix):
    global bad
    try:
        r = f()
        print("bien:", what + (f" ({r})" if isinstance(r, str) else ""))
        return r
    except Exception as e:  # noqa: BLE001
        bad += 1
        print(f"MAL:  {what}\n      {e}\n      Se arregla en: {fix}")


def alive():
    try:
        get(C["api"] + C["paths"]["games"].format(index=0))
    except urllib.error.HTTPError as e:
        assert e.code in (401, 403), f"contesta {e.code} sin clave, y se esperaba 403"
        return "pide clave, como debe"
    raise AssertionError("contesta sin pedir clave")


def documented():
    html = get(DOCS).decode("utf-8", "replace")
    missing = []
    for name, p in C["paths"].items():
        shape = re.sub(r"\{(\w+)\}", lambda m: {"mod": "{modId}", "file": "{fileId}"}.get(m[1], "{" + m[1] + "}"), p.split("?")[0])
        if shape not in html:
            missing.append(f"{name}: {shape}")
    assert not missing, "ya no salen: " + ", ".join(missing)
    fields = [w for w in ("allowModDistribution", "downloadUrl", "fileFingerprint", "hashes", "x-api-key", "searchFilter", "sortField", "classId") if w not in html]
    assert not fields, "ya no se nombran: " + ", ".join(fields)


print("Mirando", C["api"])
check("la API está donde se espera", alive, "curseforge.json → api, paths.games")
check("la documentación nombra todo lo que se usa", documented, "curseforge.json → paths, y rust/api.rs si han cambiado los campos")

if "--mi-clave" in sys.argv:
    f = CONF / "curseforge.clave"
    if not f.is_file():
        sys.exit("No hay ninguna clave guardada: ponla antes en Ajustes.")
    KEY = f.read_text().strip()
    P = C["paths"]
    api = lambda p, body=None: json.loads(get(C["api"] + p, KEY, body))  # noqa: E731

    def need(o, *names):
        lost = [n for n in names if n not in o]
        assert not lost, "faltan campos: " + ", ".join(lost)

    def games():
        d = api(P["games"].format(index=0))
        need(d, "data", "pagination")
        need(d["data"][0], "id", "name")
        return f"{d['pagination']['totalCount']} juegos"

    def classes():
        d = api(P["categories"].format(game=432))["data"]
        assert any(c.get("isClass") for c in d), "ninguna es un apartado (isClass)"

    def search():
        q = P["search"].format(**{"game": 432, "class": 6, "query": "", "sort": C["sorts"][0]["id"], "order": "desc", "index": 0, "size": 5})
        d = api(q)
        m = d["data"][0]
        need(m, "id", "gameId", "classId", "name", "summary", "links", "authors", "logo", "screenshots", "downloadCount", "dateModified", "allowModDistribution")
        return m

    def files(m):
        d = api(P["files"].format(mod=m["id"], index=0, size=5))["data"][0]
        need(d, "id", "modId", "displayName", "fileName", "releaseType", "fileStatus", "hashes", "fileDate", "fileLength", "downloadUrl", "gameVersions", "dependencies", "isAvailable")
        assert any(h.get("algo") == 1 for h in d["hashes"]), "no trae la suma SHA-1 (algo 1)"
        u = d["downloadUrl"]
        host = u.split("/")[2] if u else None
        assert host is None or host in C["file_hosts"], f"los archivos salen de {host}: añádelo a file_hosts si es de CurseForge"
        assert api(P["file"].format(mod=m["id"], file=d["id"]))["data"]["id"] == d["id"]
        assert api(P["files_by_id"], {"fileIds": [d["id"]]})["data"][0]["id"] == d["id"]

    check("los juegos", games, "rust/api.rs (games). Si es 403, la clave no vale")
    check("los apartados de Minecraft", classes, "rust/api.rs (classes)")
    mod = check("las listas", search, "rust/api.rs (search, project)")
    if mod:
        check("la ficha", lambda: need(api(P["mod"].format(mod=mod["id"]))["data"], "id", "name"), "rust/api.rs (project)")
        check("la descripción", lambda: need(api(P["description"].format(mod=mod["id"])), "data"), "rust/api.rs (description)")
        check("los archivos", lambda: files(mod), "rust/api.rs (file) y curseforge.json → file_hosts")
        check("varios a la vez", lambda: need(api(P["mods_by_id"], {"modIds": [mod["id"]]})["data"][0], "id", "name"), "rust/api.rs (names)")
else:
    print("Sin clave no se puede mirar el formato de las respuestas: usa --mi-clave.")

print("TODO BIEN" if not bad else f"{bad} cosas por arreglar")
sys.exit(1 if bad else 0)
