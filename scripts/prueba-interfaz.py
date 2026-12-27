#!/usr/bin/env python3
"""Prueba en la app de verdad lo que es común a todas las tiendas: la lista de
deseados (con cada tienda, sin conexión y tras cerrar la app), ampliar la
portada, que los filtros se recuerden y que la barra de arriba quepa con todas
las tiendas en los idiomas largos, que la cola no repita actualizaciones y que se abra la
carpeta de tus programas. Pantalla invisible, carpeta personal de prueba
y un itch.io, un CurseForge y un flatpak de mentira: no toca nada tuyo. Usa el catálogo de Flathub de verdad.

    python3 scripts/prueba-interfaz.py RUTA/linux-store [CARPETA_DE_CAPTURAS [portadas|filtros|firmados|autores|barra|deseados|cola|programas|juegos]]
"""
import json
import os
import pathlib
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from pasos import ROOT, Lab, Steps, fake_browser, fake_flatpak, fake_itch, keep_pictures  # noqa: E402

lab = Lab(False)
lab.new_home()
home = pathlib.Path(lab.env["HOME"])
conf = home / ".config/linux-store"
SETTINGS = json.dumps({"flatpak_scope": "user", "welcomed": True, "language": "es"})
(conf / "settings.json").write_text(SETTINGS)
fake, site = fake_itch(conf)
s = Steps(lab, os.path.abspath(sys.argv[1]), sys.argv[2] if len(sys.argv) > 2 else None)
WISHES = home / ".local/share/linux-store/deseados.json"
saved = lambda: json.loads(WISHES.read_text())  # noqa: E731

# El corazón de una tarjeta sale al pasar por ella.
HEART = """const c = [...document.querySelectorAll(".view.active .wished")].find((x) => x.innerText.includes(arguments[0]) && x.offsetParent);
c.dispatchEvent(new MouseEvent("mouseenter")); await frame(); await frame(); const h = c.querySelector(".heart"); h.click(); await new Promise((r) => setTimeout(r, 700)); return h.getAttribute("aria-pressed");"""


def wishes():
    # --- Deseados: guardar desde tarjeta y desde ficha, en cada tienda.
    if cf:  # Aquí CurseForge tiene que estar apagada, como viene.
        s.close()
        (conf / "curseforge.clave").unlink()
        (conf / "settings.json").write_text(SETTINGS)
        s.open()
    s.click("Explorar", ".tabs")
    s.js("await until(() => document.querySelector('.home .app-card')); return 1;")
    name = s.js("return document.querySelector('.home .app-card .name').innerText;")
    source = s.js("return document.querySelector('.home .app-card .badge').innerText;")
    s.js(HEART, name)
    s.see("está en tus deseados")
    s.shot("tarjeta-guardada")
    s.click("GitHub", ".tabs")
    s.js("await until(() => document.querySelector('.view.active .repo')); return 1;")
    repo = s.js("return document.querySelector('.view.active .repo .name').innerText;")
    s.js(HEART, repo)
    s.click("itch.io", ".tabs")
    s.see("Juego de Pago")
    s.click("Juego de Pago", ".view.active")
    s.see("Hay que comprarlo.")
    s.click("Añadir Juego de Pago a tus deseados", ".detail")
    s.see("Juego de Pago está en tus deseados")
    s.click("Volver", ".detail")
    s.click("Deseados", ".tabs")
    s.see("3 guardados en este equipo")
    for x in (source, "GitHub", "itch.io", name, repo, "$4.99"):
        s.see(x)
    lab.wait(lambda: sum(bool(w["icon"]) for w in saved()) >= 2, "los iconos guardados")
    s.shot("deseados")
    # Se abre en su tienda y «Volver» regresa aquí.
    s.click("Juego de Pago", ".view.active")
    s.see("Hay que comprarlo.")
    s.click("Volver", ".detail")
    s.see("3 guardados en este equipo")
    folders(name)

    # --- Sin conexión y tras cerrar: siguen con nombre e icono. Lo que la
    # tienda ya no tiene se marca y no se borra.
    s.close()
    v = saved()
    for w in v:
        w["checked"] = 0
    v.append({"store": "flatpak", "id": "org.no.Existe", "name": "Ya No Está", "added": 1})
    v.append({"store": "curseforge", "id": "238222", "added": 1})
    v.append({"store": "itch", "id": f"{site}/autora/quitado", "name": "Juego Quitado", "added": 1})
    WISHES.write_text(json.dumps(v))
    s.open()
    s.js("await until(() => document.querySelector('.home .app-card')); return 1;")
    s.click("Deseados", ".tabs")
    s.see("6 guardados en este equipo")
    s.see("Ya No Está")
    s.see("Me lo pido")
    s.see("Tienda desactivada en Ajustes")
    s.see("Proyecto 238222")
    lab.wait(lambda: s.text().count("No disponible") >= 2, "que marque lo que ya no está", 60)
    s.shot("deseados-no-disponibles")
    assert len(saved()) == 6 and all("CurseForge" not in json.dumps(w) for w in saved()), saved()
    fake.terminate()
    fake.wait()
    s.click("Quitar Juego Quitado de tus deseados", ".view.active")
    s.see("5 guardados en este equipo")
    s.see("Juego de Pago")
    pics = s.js("return [...document.querySelectorAll('.view.active .wish img')].filter((i) => i.naturalWidth > 0).length;")
    assert pics >= 2, f"iconos a la vista: {pics}"
    print("bien: sin conexión,", pics, "iconos")


def folders(app):
    """Carpetas que mezclan tiendas: crear, meter, renombrar y borrar."""
    PAGE = ".view.active"
    shown = lambda: s.js("return [...document.querySelectorAll('.view.active .wish .name')].map((e) => e.innerText);")  # noqa: E731
    named = lambda x: s.js("""const i = document.querySelector("#folder-name"); i.value = arguments[0]; i.dispatchEvent(new Event("input", { bubbles: true })); await frame(); i.form.requestSubmit(); await new Promise((r) => setTimeout(r, 500)); return 1;""", x)  # noqa: E731
    s.click("Elegir la carpeta de Juego de Pago", PAGE)
    s.click("Nueva carpeta", ".dialog")
    named("  Para el finde ")
    s.click(f"Elegir la carpeta de {app}", PAGE)
    s.shot("elegir-carpeta")
    s.click("Para el finde", ".dialog")
    s.click("Para el finde", PAGE)
    assert sorted(shown()) == sorted(["Juego de Pago", app]), shown()
    s.shot("carpeta")
    s.click("Nueva carpeta", PAGE)
    named("para el finde")
    s.see("Ya hay una carpeta que se llama así.")
    s.click("Cancelar", ".dialog")
    s.click("Cambiar el nombre", PAGE)
    named("Vacaciones")
    assert sorted(shown()) == sorted(["Juego de Pago", app]), shown()
    assert {w["folder"] for w in saved()} == {"", "Vacaciones"}, saved()
    s.click("Nueva carpeta", PAGE)
    named("Otra")
    s.see("Esta carpeta está vacía.")
    s.click("Borrar la carpeta", PAGE)
    s.click("Borrar", ".dialog")
    s.gone("Otra")
    s.click("Vacaciones", PAGE)
    s.click("Borrar la carpeta", PAGE)
    s.see("Lo que tiene dentro sigue en tus deseados, sin carpeta.")
    s.click("Borrar", ".dialog")
    assert len(shown()) == 3 and {w["folder"] for w in saved()} == {""}, saved()
    # Una que se queda, para lo que sigue.
    s.click("Elegir la carpeta de Juego de Pago", PAGE)
    s.click("Nueva carpeta", ".dialog")
    named("Me lo pido")
    print("bien: carpetas")


IMG = "https://img.itch.zone/prueba"
# Qué imagen se ve en el visor: la de la app, de qué tamaño y con qué nombre.
SHOWN = """const l = document.querySelector(".lightbox"); if (!l) return null;
await until(() => [...l.querySelectorAll(".full.show")].length); await new Promise((r) => setTimeout(r, 450));
const at = [...l.querySelectorAll(".dot")].findIndex((d) => d.classList.contains("on"));
const i = l.querySelectorAll(".slide")[Math.max(at, 0)].querySelector(".full"); const b = i.getBoundingClientRect();
return { alt: i.alt, w: i.naturalWidth, shown: Math.round(b.width), right: Math.round(b.right), bottom: Math.round(b.bottom), n: l.querySelectorAll(".slide").length, vw: innerWidth, vh: innerHeight };"""


def viewer(name, big, n):
    """El visor está abierto con la portada, a la mayor resolución que hay y sin
    salirse; Escape cierra solo el visor."""
    v = s.js(SHOWN)
    assert v and name in v["alt"] and v["w"] >= big and v["n"] >= n, v
    assert v["right"] <= v["vw"] and v["bottom"] <= v["vh"], v
    s.shot(f"ampliada-{name.lower().replace(' ', '-')}")
    print("bien: ampliada", v)


def closed():
    s.key("Escape")
    s.js("await until(() => !document.querySelector('.lightbox')); return 1;")
    assert s.js("return !!document.querySelector('.detail h1');"), "Escape también cierra la ficha"
    print("bien: Escape cierra solo el visor")


def covers():
    """Ampliar la portada o el icono, en cada tienda."""
    s.click("itch.io", ".tabs")
    s.js("await until(() => document.querySelector('.view.active .game')); return 1;")
    s.click("Juego de Pago", ".view.active")
    s.see("Hay que comprarlo.")
    # Las capturas se cierran con Escape sin salir de la ficha.
    s.click("Ver captura 1", ".detail")
    s.js("await until(() => document.querySelector('.lightbox')); return 1;")
    closed()
    s.click("Ampliar la portada", ".detail")
    viewer("Juego de Pago", 1260, 3)
    s.key("ArrowRight")
    assert "2 de 3" in s.js(SHOWN)["alt"], s.js(SHOWN)
    s.key("ArrowLeft")
    assert "Juego de Pago" in s.js(SHOWN)["alt"]
    closed()
    s.click("Volver", ".detail")
    s.click("Explorar", ".tabs")
    s.js("await until(() => document.querySelector('.home .app-card')); document.querySelector('.home .app-card').click(); await until(() => document.querySelector('.detail h1')); return 1;")
    name = s.js("return document.querySelector('.detail h1').innerText;")
    s.click("Ampliar el icono", ".detail")
    viewer(name, 128, 1)
    closed()
    s.click("Volver", ".detail")
    s.click("GitHub", ".tabs")
    s.js("await until(() => document.querySelector('.view.active .repo')); document.querySelector('.view.active .repo').click(); await until(() => document.querySelector('.detail h1')); return 1;")
    name = s.js("return document.querySelector('.detail h1').innerText;")
    s.click("Ampliar el icono", ".detail")
    viewer(name, 64, 1)
    closed()
    s.click("Volver", ".detail")


def pick(label, value):
    """Elige en un desplegable de la pestaña que se ve."""
    ok = s.js("""const e = [...document.querySelectorAll(".view.active select")].find((x) => (x.getAttribute("aria-label") ?? x.closest("label")?.innerText ?? "").startsWith(arguments[0]) && x.offsetParent);
    if (!e) return false; e.selectedIndex = arguments[1]; e.dispatchEvent(new Event("change", { bubbles: true })); await new Promise((r) => setTimeout(r, 500)); return true;""", label, value)
    assert ok, f"no hay desplegable «{label}»"


def picked(label):
    return s.js("""const e = [...document.querySelectorAll(".view.active select")].find((x) => (x.getAttribute("aria-label") ?? x.closest("label")?.innerText ?? "").startsWith(arguments[0]) && x.offsetParent); return e ? e.selectedIndex : null;""", label)


def curseforge():
    """La pestaña de CurseForge, con el de mentira y una clave de prueba."""
    s.close()
    p = subprocess.Popen([sys.executable, ROOT / "curseforge/pruebas/cf_falso.py"], stdout=subprocess.PIPE, text=True, env={**os.environ, "CF_LOGO": CF_LOGO})
    (conf / "curseforge.json").write_text(json.dumps({"api": p.stdout.readline().strip()}))
    s.open()
    s.click("Menú y ajustes")
    s.see("Provisional")
    s.js("""const i = document.querySelector(".dialog input[type=password]"); i.value = "clave-de-prueba-1234567890-1234567890"; i.dispatchEvent(new Event("input", { bubbles: true })); await frame(); i.form.querySelector("button").click(); return 1;""")
    s.see("Cambiar la clave")
    s.click("Listo", ".dialog")
    return p


def signed():
    """El aviso de que nadie revisa lo de GitHub sobra si solo se ve lo firmado."""
    WARN = "Tener muchas estrellas no significa que sea seguro."
    s.click("GitHub", ".tabs")
    s.click("Todos", ".view.active")
    s.see(WARN)
    pick("Firma", 1)
    s.gone(WARN)
    s.shot("github-firmados")
    pick("Firma", 0)
    s.see(WARN)


def authors():
    """El autor de una ficha lleva a lo demás que tiene en esa tienda."""
    s.click("GitHub", ".tabs")
    s.js("await until(() => document.querySelector('.view.active .repo')); document.querySelector('.view.active .repo').click(); await until(() => document.querySelector('.detail .by')); return 1;")
    who = s.js("return document.querySelector('.detail .by').innerText;").removeprefix("de ")
    s.click(f"de {who}", ".detail")
    s.see(f"Todo lo de {who}")
    end = time.time() + 20
    while set(got := s.js("return [...document.querySelectorAll('.view.active .repo .owner')].map((e) => e.textContent);")) != {who}:
        if time.time() > end:
            s.shot("fallo")
            sys.exit(f"MAL: salen proyectos de {got}, no de {who}")
        time.sleep(0.2)
    s.shot("autor-github")
    # Del catálogo: alguien con varias apps, y «Atrás» vuelve a la ficha.
    s.click("Explorar", ".tabs")
    s.fill("header input", "KCalc")
    s.js("await until(() => [...document.querySelectorAll('.results .app-card .name')].some((e) => e.innerText === 'KCalc')); [...document.querySelectorAll('.results .app-card')].find((c) => c.querySelector('.name').innerText === 'KCalc').click(); await until(() => document.querySelector('.detail .by')); return 1;")
    who = s.js("return document.querySelector('.detail .by').innerText;")
    s.click(who, ".detail")
    s.see(f"Todo lo de {who}")
    n = s.js("await until(() => document.querySelectorAll('.results .app-card').length > 5); return document.querySelectorAll('.results .app-card').length;")
    s.shot("autor-catalogo")
    s.fill("header input", "")
    print("bien: autores,", n, "de", who)


def filters():
    """Lo elegido en GitHub y en CurseForge sigue ahí al volver a abrir."""
    global cf
    cf = cf or curseforge()
    s.click("CurseForge", ".tabs")
    s.see("Mod de prueba")
    s.click("Mod de prueba", ".view.active")
    s.see("Sin firma")
    s.click("Ampliar el icono", ".detail")
    viewer("Mod de prueba", 400, 1)
    closed()
    s.click("Volver", ".detail")
    pick("Ordenar", 2)
    s.click("GitHub", ".tabs")
    s.click("Todos", ".view.active")
    s.js("await until(() => document.querySelector('.view.active .repo')); return 1;")
    pick("Lenguaje", 2)
    pick("Ordenar", 1)
    lang = picked("Lenguaje")
    assert lang == 2 and picked("Ordenar") == 1
    s.shot("github-filtrado")
    time.sleep(2)  # WebKit tarda un poco en guardar.
    s.close()
    s.open()
    s.click("GitHub", ".tabs")
    s.click("Todos", ".view.active")
    s.js("await until(() => document.querySelector('.view.active .repo')); return 1;")
    assert (picked("Lenguaje"), picked("Ordenar")) == (2, 1), (picked("Lenguaje"), picked("Ordenar"))
    s.click("Quitar filtros", ".view.active")
    assert (picked("Lenguaje"), picked("Ordenar")) == (0, 1), (picked("Lenguaje"), picked("Ordenar"))
    s.click("CurseForge", ".tabs")
    s.see("Mod de prueba")
    assert picked("Ordenar") == 2, picked("Ordenar")
    print("bien: los filtros de GitHub y CurseForge se recuerdan")


def bar():
    """Con todas las tiendas y en idiomas largos, la barra no se sale ni se pisa."""
    global cf
    cf = cf or curseforge()
    for lang in ("de", "ru", "fr", "ja", "es"):
        s.close()
        v = json.loads((conf / "settings.json").read_text())
        (conf / "settings.json").write_text(json.dumps({**v, "language": lang}))
        s.open()
        s.js("[...document.querySelectorAll('.tabs button')].find((b) => b.innerText.includes('itch.io')).click(); await until(() => document.querySelector('.view.active .game')); await new Promise((r) => setTimeout(r, 500)); return 1;")
        m = s.js("""const box = (e) => e.getBoundingClientRect(); const parts = [...document.querySelectorAll(".titlebar button, .titlebar input")].filter((e) => e.offsetParent);
        const over = []; for (const a of parts) for (const b of parts) { if (a === b || a.contains(b) || b.contains(a)) continue; const x = box(a), y = box(b); if (Math.min(x.right, y.right) - Math.max(x.left, y.left) > 1 && Math.min(x.bottom, y.bottom) - Math.max(x.top, y.top) > 1 && !a.closest(".search") && !b.closest(".search")) over.push(a.innerText + "|" + b.innerText); }
        return { tabs: document.querySelectorAll(".tabs button").length, right: Math.round(Math.max(...parts.map((e) => box(e).right))), vw: innerWidth, wide: document.documentElement.scrollWidth, over };""")
        s.shot(f"barra-{lang}")
        assert m["tabs"] >= 7 and m["right"] <= m["vw"] and m["wide"] <= m["vw"] and not m["over"], (lang, m)
        print("bien: la barra en", lang, m)


def updates():
    """Lo que ya está en la cola no se vuelve a pedir: ni «Actualizar todo»
    después de pedirlas una a una, ni al revés."""
    apps = {"org.prueba.Uno": "Uno", "org.prueba.Dos": "Dos", "org.prueba.Tres": "Tres"}
    real = s.binary
    s.close()
    s.binary, done = fake_flatpak(lab, real, apps)
    group = """const g = [...document.querySelectorAll(".view.active section.group")].find((x) => x.querySelector(".badge.flatpak"));"""
    state = lambda: s.js(group + """return g && { all: !g.querySelector(".ghead .btn.filled").disabled, free: g.querySelectorAll(":is(.app, .row) .btn").length, rows: [...g.querySelectorAll(".app, .row")].map((x) => x.innerText.replace(/\\s+/g, " ").trim()) };""")  # noqa: E731
    press = lambda i: s.js(group + """[...g.querySelectorAll(":is(.app, .row) .btn")][arguments[0]].click(); await new Promise((r) => setTimeout(r, 250)); return 1;""", i)  # noqa: E731
    everything = lambda: s.js(group + """g.querySelector(".ghead .btn.filled").click(); await new Promise((r) => setTimeout(r, 250)); return 1;""")  # noqa: E731
    try:
        s.open()
        s.click("Actualizaciones", ".tabs")
        lab.wait(lambda: (state() or {}).get("free") == 3, "las tres actualizaciones de mentira", 60)
        press(0)
        press(0)
        assert state()["all"], ("aún queda una por pedir", state())
        press(0)
        s.shot("en-cola")
        now = state()
        assert not now["all"] and not now["free"], ("ya están todas en la cola", now)
        print("bien: con todas en la cola no se puede pedir «Actualizar todo»")
        # Se quita la última de la cola: se nota ya, sin esperar a la que está en marcha.
        s.click("Quitar org.prueba.Tres de la cola", ".panel")
        now = state()
        assert now["all"] and now["free"] == 1, ("vuelve a estar libre", now)
        print("bien: quitar una de la cola la deja libre al momento")
        everything()
        now = state()
        assert not now["all"] and not now["free"], ("«Actualizar todo» ya las incluye", now)
        s.shot("todo-en-cola")
        lab.wait(lambda: state() is None, "que termine todo", 60)
        assert [x.split(" -- ")[1:] for x in done()] == [["org.prueba.Uno"], ["org.prueba.Dos"], []], done()
        print("bien: tres procesos, y ninguno de más")
    finally:
        s.close()
        s.binary = real
        s.open()


# Un gestor de archivos de mentira: apunta lo que le piden marcar.
FILES = """
import sys
from gi.repository import Gio, GLib
xml = '<node><interface name="org.freedesktop.FileManager1"><method name="ShowItems"><arg type="as" direction="in"/><arg type="s" direction="in"/></method></interface></node>'
def call(bus, sender, path, iface, method, args, inv):
    open(sys.argv[1], "a").write("marca " + " ".join(args.unpack()[0]) + "\\n")
    inv.return_value(None)
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
bus.register_object("/org/freedesktop/FileManager1", Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0], call, None, None)
Gio.bus_own_name_on_connection(bus, "org.freedesktop.FileManager1", 0, lambda *a: print("listo", flush=True), None)
GLib.MainLoop().run()
"""


def programs():
    """«Tus apps»: el botón abre la carpeta del programa, también con espacios y
    cuando el lanzador apunta a un enlace."""
    opened = fake_browser(lab)
    place = home / "Mis apps/Herramienta"
    place.mkdir(parents=True)
    for n in ("Herramienta.AppImage", "suelto"):
        (place / n).write_bytes(b"1234")
    (home / "bin").mkdir(exist_ok=True)
    (home / "bin/enlazado").symlink_to(place / "suelto")
    apps = home / ".local/share/applications"
    apps.mkdir(parents=True, exist_ok=True)
    for i, name, prog in (("a", "Herramienta", place / "Herramienta.AppImage"), ("b", "Enlazado", home / "bin/enlazado")):
        (apps / f"{i}.desktop").write_text(f'[Desktop Entry]\nType=Application\nName={name}\nExec="{prog}" %U\n')
    s.close()
    s.open()
    log = home / "abierto.txt"
    s.click("Instaladas", ".tabs")
    s.see("Enlazado")
    s.shot("programas")
    for name in ("Herramienta", "Enlazado"):
        log.write_text("")
        s.click(f"Abrir la carpeta de {name}", ".view.active")
        opened(str(place))
        assert log.read_text().strip() in (str(place), place.as_uri()), log.read_text()
    # Una de la tienda, desde la lista y desde su ficha.
    log.write_text("")
    row = s.js("""const r = [...document.querySelectorAll(".view.active .row")].find((r) => r.querySelector("button.main") && r.querySelector(".folder")); r.querySelector(".folder").click(); return r.querySelector(".name").innerText;""")
    lab.wait(lambda: log.read_text().strip(), f"la carpeta de {row}")
    first = log.read_text()
    log.write_text("")
    s.js("""[...document.querySelectorAll(".view.active .row button.main")].find((b) => b.querySelector(".name").innerText === arguments[0]).click(); return 1;""", row)
    s.js("await until(() => document.querySelector('.detail .actions .btn.danger')); return 1;")
    s.shot("ficha")
    s.click(f"Abrir la carpeta de {row}", ".detail")
    lab.wait(lambda: log.read_text().strip(), "la carpeta desde la ficha")
    assert log.read_text() == first, (first, log.read_text())
    s.click("Volver", ".detail")
    print("bien:", row, "en", first.strip())
    # Con un gestor de archivos que sabe marcar, le llega el programa.
    log.write_text("")
    files = lab.start([sys.executable, "-c", FILES, str(log)], stdout=subprocess.PIPE)
    files.stdout.readline()
    s.click("Abrir la carpeta de Enlazado", ".view.active")
    lab.wait(lambda: log.read_text().strip(), "que se marque el programa")
    assert log.read_text().strip() == "marca " + (place / "suelto").as_uri(), log.read_text()
    print("bien: marca el programa en su carpeta")
    lab.stop(files)
    # Se borra con la lista a la vista: se dice, no se abre otra cosa.
    log.write_text("")
    (place / "Herramienta.AppImage").unlink()
    s.click("Abrir la carpeta de Herramienta", ".view.active")
    s.see("Esa app ya no está en tu carpeta de lanzadores.")
    assert not log.read_text(), log.read_text()
    print("bien: carpeta de tus programas")


def steam_and_removal():
    """Lo de Steam sale en su apartado, y un programa suelto se elimina con su
    carpeta. No se pulsa «Abrir» en los juegos: abriría el Steam de verdad."""
    steam = home / ".local/share/Steam/steamapps"
    for i, name in (("4000000001", "Juego de prueba"), ("4000000002", "Proton Experimental")):
        (steam / "common" / name).mkdir(parents=True)
        (steam / f"appmanifest_{i}.acf").write_text(f'"AppState"\n{{\n\t"appid"\t\t"{i}"\n\t"name"\t\t"{name}"\n\t"StateFlags"\t\t"4"\n\t"installdir"\t\t"{name}"\n\t"SizeOnDisk"\t\t"1048576"\n}}\n')
    tool = home / ".local/opt/martillo"
    tool.mkdir(parents=True)
    (tool / "martillo").write_bytes(b"1234")
    loose = home / "Proyecto/salida"
    loose.mkdir(parents=True)
    (loose / "clavo").write_bytes(b"1234")
    apps = home / ".local/share/applications"
    apps.mkdir(parents=True, exist_ok=True)
    for i, name, prog in (("martillo", "Martillo", tool / "martillo"), ("clavo", "Clavo", loose / "clavo")):
        (apps / f"{i}.desktop").write_text(f'[Desktop Entry]\nType=Application\nName={name}\nExec="{prog}"\n')
    s.close()
    s.open()
    s.click("Instaladas", ".tabs")
    s.see("Juego de prueba")
    assert "Proton Experimental" not in s.text()
    buttons = lambda: s.js("return [...document.querySelectorAll('.view.active [aria-label]')].map((b) => b.getAttribute('aria-label'));")  # noqa: E731
    have = buttons()
    assert "Eliminar Juego de prueba" in have and "Eliminar Martillo" in have and "Eliminar Clavo" not in have, have
    s.shot("juegos")
    s.click("Eliminar Martillo", ".view.active")
    s.see(".local/opt/martillo")
    s.shot("eliminar-programa")
    s.js("""const b = [...document.querySelectorAll("dialog button, .modal button, [role=dialog] button")].find((b) => b.classList.contains("danger")); b.click(); return 1;""")
    lab.wait(lambda: not tool.exists() and not (apps / "martillo.desktop").exists(), "que se elimine el programa")
    assert (loose / "clavo").exists() and (apps / "clavo.desktop").exists()
    print("bien: Steam en su apartado y un programa suelto eliminado con su carpeta")


cf = None
CF_LOGO = "https://media.forgecdn.net/prueba/mod.png"
PARTS = {"portadas": covers, "filtros": filters, "firmados": signed, "autores": authors, "barra": bar, "deseados": wishes, "cola": updates, "programas": programs, "juegos": steam_and_removal}
keep_pictures(lab, {f"{IMG}/juego-de-pago.png": (315, 250), f"{IMG}/original/juego-de-pago.png": (1260, 1000), f"{IMG}/captura-1.png": (1920, 1080), f"{IMG}/captura-2.png": (800, 600), CF_LOGO: (400, 400)})
try:
    s.open()
    for k in sys.argv[3:] or PARTS:
        PARTS[k]()
    print("TODO BIEN")
finally:
    fake.terminate()
    if cf:
        cf.terminate()
    s.close()
    lab.close()
