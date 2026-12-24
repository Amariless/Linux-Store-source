#!/usr/bin/env python3
"""Catálogo de la pestaña GitHub: src-tauri/data/github.jsonl

    scripts/github-catalog.py               la lista general
    scripts/github-catalog.py appimagehub   la de AppImageHub (appimagehub.jsonl)

Sin cuenta, la API de GitHub solo deja 60 consultas por hora: no llega para
saber qué proyectos traen algo instalable, si publican firma o qué icono usan.
Este script lo reúne de antemano (con tu sesión de `gh`, solo lectura) y la app
lo lleva dentro. Conviene pasarlo antes de publicar cada versión.

Salen los proyectos de Flathub que están en GitHub y los de varios temas, pero
solo si su última versión trae un AppImage, .deb, .rpm, paquete de Arch o
.flatpak. Solo guarda datos públicos de los proyectos.
"""
import concurrent.futures as cf
import gzip
import json
import os
import re
import struct
import subprocess
import sys
import time
import urllib.request
import xml.etree.ElementTree as ET

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src-tauri", "data", "github.jsonl")
APPSTREAM = "https://dl.flathub.org/repo/appstream/x86_64/appstream.xml.gz"
HUB = "https://appimage.github.io/feed.json"
HUB_OUT = os.path.join(os.path.dirname(OUT), "appimagehub.jsonl")
TOPICS = ["appimage", "linux-app", "linux-desktop", "flatpak", "desktop-app topic:linux", "electron topic:linux", "electron-app",
          "tauri topic:linux", "tauri-app", "gtk4", "qt6", "deb topic:rpm", "emulator topic:linux", "music-player topic:linux"]
MIN_STARS = 25

REPO = re.compile(r"https?://(?:www\.)?github\.com/([\w.-]{1,100})/([\w.-]{1,100})", re.I)
KINDS = [("appimage", (".appimage",)), ("deb", (".deb",)), ("rpm", (".rpm",)), ("pacman", (".pkg.tar.zst", ".pkg.tar.xz", ".pacman")), ("bundle", (".flatpak",))]
SIGN = (".sig", ".asc", ".gpg", ".minisig", ".sigstore", ".sigstore.json")
ARM64 = re.compile(r"aarch64|arm-?_?64|armv8", re.I)
ALIEN = re.compile(r"arm(v?[67]|hf|el)|i[3-6]86|ia32|x86(?![_-]?64)|riscv|ppc64|s390|loong|mips|\.src\.rpm|[._-]darwin|macos", re.I)
# Dónde suele estar el icono de la app.
ICONS = ["src-tauri/icons/128x128@2x.png", "src-tauri/icons/icon.png", "build/icon.png", "build/icons/256x256.png", "resources/icon.png", "assets/icon.png",
         "icon.png", "logo.png", "assets/logo.png", "public/icon.png", "public/logo.png", "images/icon.png", "images/logo.png", "docs/logo.png", "data/icon.png", "icon.svg", "logo.svg"]
# Los de las plantillas no son de la app.
CATS = [  # (categoría de la tienda, temas de GitHub)
    ("Game", "game games gaming emulator emulation emulators minecraft game-launcher launcher steam retro-gaming"),
    ("AudioVideo", "music music-player audio audio-player video video-player media-player podcast youtube youtube-downloader yt-dlp mpv ffmpeg streaming spotify recorder screen-recorder midi daw subtitles player"),
    ("Graphics", "image image-viewer image-editor graphics photo photography drawing design 3d paint screenshot svg pixel-art cad raw-image wallpaper"),
    ("Office", "notes note-taking markdown markdown-editor pdf ebook ebook-reader office todo productivity calendar task-manager kanban knowledge-base latex writing epub notes-app pomodoro"),
    ("Network", "browser web-browser email chat messenger discord telegram whatsapp matrix irc vpn proxy torrent bittorrent rss ftp ssh sftp file-sharing file-transfer network download-manager downloader v2ray clash wireguard remote-desktop"),
    ("Development", "ide editor code-editor text-editor developer-tools devtools git database sql api docker kubernetes api-client rest-client gui-toolkit programming debugger git-gui hex-editor reverse-engineering sdk compiler framework llm ai"),
    ("Education", "education learning language-learning flashcards anki dictionary translation translator math school"),
    ("Science", "science astronomy physics chemistry biology bioinformatics robotics simulation electronics statistics machine-learning data-science gis maps"),
    ("System", "terminal terminal-emulator file-manager system-monitor backup virtualization virtual-machine disk partition drivers monitoring package-manager bluetooth keyboard usb sysadmin packaging wine hardware rgb"),
    ("Utility", "utility utilities clipboard password-manager security encryption privacy calculator converter file-sync automation ocr qr-code authenticator 2fa tool tools cli"),
]


def get(url, limit=40 << 20):
    r = urllib.request.Request(url, headers={"User-Agent": "linux-store-catalog"})
    with urllib.request.urlopen(r, timeout=30) as f:
        return f.read(limit)


def gh(*args, data=None, tries=4):
    for i in range(tries):
        p = subprocess.run(["gh", "api", *args], input=data, capture_output=True, text=True)
        try:
            v = json.loads(p.stdout)
        except ValueError:
            v = None
        if p.returncode == 0 or (v and isinstance(v, dict) and v.get("data")):
            return v
        if "404" in p.stderr or "Not Found" in p.stderr:
            return None
        time.sleep(5 * (i + 1) if "rate limit" not in p.stderr.lower() else 30)
    return None


def flathub():
    """repo en minúsculas → (id, categorías)."""
    root = ET.fromstring(gzip.decompress(get(APPSTREAM)))
    out = {}
    for c in root.iter("component"):
        if c.get("type") not in ("desktop-application", "desktop"):
            continue
        urls = {u.get("type"): u.text or "" for u in c.findall("url")}
        for k in ("vcs-browser", "homepage", "bugtracker"):
            m = REPO.match(urls.get(k, ""))
            if m and m[1].lower() != "flathub":
                key = f"{m[1]}/{m[2].removesuffix('.git')}".lower()
                cats = [x.text for x in c.findall("categories/category")]
                # Si un proyecto tiene varias apps, la que se llama como él.
                if key not in out or c.findtext("id", "").lower().endswith(key.split("/")[1]):
                    out[key] = (c.findtext("id"), cats)
                break
    return out


def search():
    found = set()
    for t in TOPICS:
        for page in range(1, 11):
            q = f"topic:{t} stars:>={MIN_STARS} archived:false"
            v = gh("-X", "GET", "search/repositories", "-f", f"q={q}", "-f", "sort=stars", "-f", "per_page=100", "-f", f"page={page}")
            items = (v or {}).get("items", [])
            found |= {i["full_name"] for i in items}
            time.sleep(2.2)
            if len(items) < 100:
                break
        print(f"  {t}: {len(found)}", file=sys.stderr)
    return found


REL = "{tagName publishedAt isPrerelease releaseAssets(first:100){nodes{name downloadCount digest}}}"
FIRST = f"nameWithOwner isArchived isPrivate latestRelease{REL} releases(first:1,orderBy:{{field:CREATED_AT,direction:DESC}}){{nodes{REL}}}"
FIELDS = (
    "nameWithOwner name description stargazerCount forkCount createdAt pushedAt isArchived isFork isPrivate licenseInfo{spdxId} "
    "owner{avatarUrl(size:160)} primaryLanguage{name} repositoryTopics(first:20){nodes{topic{name}}} "
    "languages(first:6,orderBy:{field:SIZE,direction:DESC}){totalSize edges{size node{name color}}} "
    'rm:object(expression:"HEAD:README.md"){... on Blob{text}} rl:object(expression:"HEAD:readme.md"){... on Blob{text}} '
    + " ".join(f'i{n}:object(expression:"HEAD:{p}"){{... on Blob{{byteSize}}}}' for n, p in enumerate(ICONS))
)


def details(batch, fields):
    q = "{" + " ".join(f"r{n}:repository(owner:{json.dumps(o)},name:{json.dumps(r)}){{{fields}}}" for n, (o, r) in enumerate(x.split("/") for x in batch)) + "}"
    v = gh("graphql", "--input", "-", data=json.dumps({"query": q}), tries=2 if len(batch) > 1 else 3)
    got = [x for x in ((v or {}).get("data") or {}).values() if x]
    if not got and len(batch) > 1:  # demasiado pesada: a trozos
        h = len(batch) // 2
        return details(batch[:h], fields) + details(batch[h:], fields)
    return got


def size(b):
    """(ancho, alto) de una imagen, o None."""
    if b[:8] == b"\x89PNG\r\n\x1a\n":
        return struct.unpack(">II", b[16:24])
    if b[:4] == b"RIFF" and b[8:12] == b"WEBP":
        if b[12:16] == b"VP8X":
            return 1 + int.from_bytes(b[24:27], "little"), 1 + int.from_bytes(b[27:30], "little")
        return None
    if b[:2] == b"\xff\xd8":
        i = 2
        while i + 9 < len(b) and b[i] == 0xFF:
            if 0xC0 <= b[i + 1] <= 0xCF and b[i + 1] not in (0xC4, 0xC8, 0xCC):
                h, w = struct.unpack(">HH", b[i + 5 : i + 9])
                return w, h
            i += 2 + struct.unpack(">H", b[i + 2 : i + 4])[0]
        return None
    head = b[:3000].decode("utf-8", "ignore")
    if "<svg" in head:
        m = re.search(r'viewBox\s*=\s*["\']\s*[\d.eE+-]+[\s,]+[\d.eE+-]+[\s,]+([\d.]+)[\s,]+([\d.]+)', head)
        m = m or re.search(r'<svg[^>]*\bwidth="([\d.]+)(?:px)?"[^>]*\bheight="([\d.]+)', head)
        return (float(m[1]), float(m[2])) if m else None
    return None


def readme_logo(text, repo):
    """Rutas de las imágenes del README que parecen el logo, en orden."""
    out = []
    for m in re.finditer(r"!\[([^\]]*)\]\(([^)\s]+)|<img\b([^>]*)>", text[:20000], re.I):
        if m[3] is not None:
            src = re.search(r'src\s*=\s*["\']([^"\']+)', m[3], re.I)
            alt = re.search(r'alt\s*=\s*["\']([^"\']*)', m[3], re.I)
            src, alt = src and src[1], alt[1] if alt else ""
        else:
            src, alt = m[2], m[1]
        if not src or re.search(r"shields\.io|badge|workflows|banner|screenshot|\.gif", src + alt, re.I):
            continue
        if not re.search(r"logo|icon|" + re.escape(repo.split("/")[1]), src + " " + alt, re.I):
            continue
        g = re.match(r"https://(?:github\.com/([^/]+/[^/]+)/(?:blob|raw)/[^/]+/|raw\.githubusercontent\.com/([^/]+/[^/]+)/(?:refs/heads/)?[^/]+/)([^?#]+)", src)
        if g and (g[1] or g[2]).lower() == repo.lower():
            out.append(g[3])
        elif not re.match(r"[a-z]+:|//", src, re.I):
            out.append(re.sub(r"^(\./|/)+", "", src.split("?")[0].split("#")[0]))
    return out[:3]


def icon(r):
    repo = r["nameWithOwner"]
    text = ((r["rm"] or {}).get("text") or (r["rl"] or {}).get("text")) or ""
    paths = readme_logo(text, repo) + [p for n, p in enumerate(ICONS) if 200 < ((r[f"i{n}"] or {}).get("byteSize") or 0) < 1 << 20]
    for p in list(dict.fromkeys(paths))[:5]:
        if ".." in p or not re.search(r"\.(png|svg|webp|jpe?g)$", p, re.I):
            continue
        url = f"https://raw.githubusercontent.com/{repo}/HEAD/{urllib.request.quote(urllib.request.unquote(p))}"
        try:
            b = get(url, (1 << 20) + 1)
        except Exception:
            continue
        wh = size(b)
        if len(b) <= 1 << 20 and wh and min(wh) >= 24 and max(wh) / min(wh) <= 1.2:
            return url
    return None


def files(rel):
    """Lo instalable de una versión: (x86_64, arm64, descargas, firmas, suma)."""
    x, a, down, sign, digest = [], [], 0, False, None
    nodes = rel["releaseAssets"]["nodes"]
    names = {n["name"] for n in nodes}
    for n in nodes:
        low = n["name"].lower()
        kind = next((k for k, e in KINDS if low.endswith(e)), None)
        if not kind or ALIEN.search(re.sub(r"x86[_-]64", "x64", low)):
            continue
        dest = a if ARM64.search(low) else x
        if kind not in dest:
            dest.append(kind)
        down += n["downloadCount"]
        sign |= any(n["name"] + e in names for e in SIGN)
        if n["digest"] and (digest is None or kind == "appimage"):
            digest = n["digest"]
    return x, a, down, sign, digest


def category(topics, flat):
    main = {c for c, _ in CATS} | {"Audio", "Video", "Settings"}
    for c in flat or []:
        if c in main:
            return {"Audio": "AudioVideo", "Video": "AudioVideo", "Settings": "System"}.get(c, c)
    score = [(sum(t in words.split() for t in topics), -n, c) for n, (c, words) in enumerate(CATS)]
    best = max(score)
    return best[2] if best[0] else None


def release(r, archived=False):
    """Su última versión, si trae algo instalable."""
    rel = r["latestRelease"] or next(iter(r["releases"]["nodes"]), None)
    if rel and not r["isPrivate"] and (archived or not r["isArchived"]):
        x, a, *_ = files(rel)
        return rel if x or a else None
    return None


def many(repos, fields, n):
    """Los detalles de muchos proyectos, de n en n."""
    out = []
    with cf.ThreadPoolExecutor(6) as ex:
        for i, got in enumerate(ex.map(lambda b: details(b, fields), [repos[i : i + n] for i in range(0, len(repos), n)])):
            out += got
            if i % 25 == 0:
                print(f"  {i * n}/{len(repos)}", file=sys.stderr, flush=True)
    return out


def row(r, rel, flat):
    x, a, down, sign, digest = files(rel)
    repo = r["nameWithOwner"]
    fid, fcats = flat.get(repo.lower(), (None, None))
    cert = False
    # GitHub guarda certificados de origen desde mayo de 2024.
    if digest and rel["publishedAt"] >= "2024-05":
        v = gh(f"repos/{repo}/attestations/{digest}?per_page=1", tries=2)
        cert = bool(v and v.get("attestations"))
    topics = [t["topic"]["name"] for t in r["repositoryTopics"]["nodes"]]
    total = r["languages"]["totalSize"] or 1
    langs = [[e["node"]["name"], round(100 * e["size"] / total, 1)] for e in r["languages"]["edges"]]
    for e in r["languages"]["edges"]:
        COLORS[e["node"]["name"]] = e["node"]["color"]
    lic = (r["licenseInfo"] or {}).get("spdxId")
    out = {
        "r": repo, "d": " ".join((r["description"] or "").split())[:220], "s": r["stargazerCount"], "f": r["forkCount"], "dl": down,
        "c": r["createdAt"][:10], "p": r["pushedAt"][:10], "v": rel["publishedAt"][:10], "l": [x for x in langs if x[1] >= 1][:5], "t": topics[:8],
        "x": x, "a": a, "sg": sign, "ct": cert, "cat": category(topics, fcats), "fh": fid,
        "i": None if fid else icon(r), "av": r["owner"]["avatarUrl"].split("?")[0], "li": lic if lic != "NOASSERTION" else None, "fk": r["isFork"],
    }
    return {k: v for k, v in out.items() if v not in (None, [], False, "", 0)}


COLORS = {}


def hub():
    """AppImageHub (appimage.github.io): su lista no dice qué está abandonado
    ni qué va firmado, así que se le pregunta a GitHub. Aquí sí entran los
    proyectos archivados o viejos: la app los enseña aparte."""
    known = {json.loads(l)["r"].lower() for l in list(open(OUT))[1:]}
    feed = {}
    for i in json.loads(get(HUB))["items"]:
        link = next((l["url"] for l in i.get("links") or [] if l["type"] == "GitHub"), "")
        m = re.fullmatch(r"([\w.-]+)/([\w.-]+)", link.removeprefix("https://github.com/").removesuffix(".git").strip("/"))
        if m:
            feed.setdefault(f"{m[1]}/{m[2]}".lower(), (f"{m[1]}/{m[2]}", i))
    print(f"{len(feed)} proyectos de AppImageHub", file=sys.stderr)
    todo = [r for k, (r, _) in feed.items() if k not in known]
    # GitHub contesta con el nombre de ahora: se pregunta por el de antes.
    rels = {r["nameWithOwner"]: rel for r in many(todo, FIRST, 15) if (rel := release(r, True)) and "appimage" in sum(files(rel)[:2], [])}
    print(f"{len(rels)} con un AppImage que bajar", file=sys.stderr)
    raw = many(list(rels), FIELDS, 5)
    with cf.ThreadPoolExecutor(6) as ex:
        rows = list(ex.map(lambda r: row(r, rels[r["nameWithOwner"]], {}) | ({"ar": True} if r["isArchived"] else {}), [r for r in raw if r["nameWithOwner"] in rels]))
    out = {}
    for x in rows:
        i = (feed.get(x["r"].lower()) or (0, {}))[1]
        cats = [c for c in i.get("categories") or [] if c]
        x["cat"] = category(x.get("t", []), cats) or x.get("cat")
        if icons := [c for c in i.get("icons") or [] if c and re.fullmatch(r"[\w./+ -]+\.(png|svg)", c) and ".." not in c]:
            x["hi"] = icons[0]
        if not x.get("d"):
            x["d"] = " ".join(re.sub(r"<[^>]*>", " ", i.get("description") or "").split())[:220]
        if x["r"].lower() not in known:
            out[x["r"].lower()] = {k: v for k, v in x.items() if v not in (None, [], False, "", 0)}
    rows = sorted(out.values(), key=lambda x: (-x.get("s", 0), x["r"]))
    head = {"date": time.strftime("%Y-%m-%d"), "colors": {k: v for k, v in sorted(COLORS.items()) if v}, "known": sorted(k for k in feed if k in known)}
    with open(HUB_OUT, "w") as f:
        for x in [head, *rows]:
            f.write(json.dumps(x, ensure_ascii=False, separators=(",", ":")) + "\n")
    print(f"{len(rows)} proyectos, {os.path.getsize(HUB_OUT) >> 10} KB", file=sys.stderr)


def main():
    if sys.argv[1:] == ["appimagehub"]:
        return hub()
    print("Flathub…", file=sys.stderr)
    flat = flathub()
    print(f"  {len(flat)} apps con proyecto en GitHub\nTemas…", file=sys.stderr)
    seen = {r.lower(): r for r in list(flat) + sorted(search())}
    repos = sorted(seen.values(), key=str.lower)
    print(f"{len(repos)} proyectos por mirar", file=sys.stderr)
    rels = {r["nameWithOwner"]: release(r) for r in many(repos, FIRST, 15)}
    good = [r for r, rel in rels.items() if rel]
    print(f"{len(good)} traen algo instalable", file=sys.stderr)
    raw = many(good, FIELDS, 5)
    with cf.ThreadPoolExecutor(8) as ex:
        rows = [x for x in ex.map(lambda r: row(r, rels[r["nameWithOwner"]], flat), raw) if x]
    rows = sorted({x["r"].lower(): x for x in rows}.values(), key=lambda x: (-x.get("s", 0), x["r"]))
    used = {l[0] for x in rows for l in x.get("l", [])}
    with open(OUT, "w") as f:
        f.write(json.dumps({"date": time.strftime("%Y-%m-%d"), "colors": {k: v for k, v in sorted(COLORS.items()) if k in used and v}}, ensure_ascii=False, separators=(",", ":")) + "\n")
        for x in rows:
            f.write(json.dumps(x, ensure_ascii=False, separators=(",", ":")) + "\n")
    print(f"{len(rows)} proyectos, {os.path.getsize(OUT) >> 10} KB", file=sys.stderr)


if __name__ == "__main__":
    main()
