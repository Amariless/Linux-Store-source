#!/usr/bin/env python3
"""Usa la app de verdad con el itch.io de mentira y mira que la pestaña haga lo
que debe: listas, ficha, entrar, instalar, abrir, actualizar, quitar y avisar
cuando itch.io cambia. Todo en una pantalla invisible y con una carpeta
personal de prueba (las de scripts/benchmark.py): no toca nada tuyo.

    python3 itch/pruebas/interfaz.py RUTA/linux-store [CARPETA_DE_CAPTURAS]

Baja butler (10 MB) de itch.io. Hace falta lo mismo que para benchmark.py.
"""
import base64
import json
import os
import pathlib
import subprocess
import sys
import time
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from benchmark import App, Lab  # noqa: E402

out = pathlib.Path(sys.argv[2]) if len(sys.argv) > 2 else None
if out:
    out.mkdir(parents=True, exist_ok=True)

lab = Lab(False)
lab.new_home()
home = pathlib.Path(lab.env["HOME"])
fake = subprocess.Popen([sys.executable, ROOT / "itch/pruebas/itch_falso.py"], stdout=subprocess.PIPE, text=True)
site = fake.stdout.readline().strip()
conf = home / ".config/linux-store"
(conf / "itch.json").write_text(json.dumps({"site": site}))
(conf / "settings.json").write_text(json.dumps({"flatpak_scope": "user", "welcomed": True, "language": "es"}))
app = None
count = 0


def shot(name):
    global count
    count += 1
    if out:
        with urllib.request.urlopen(f"{app.url}/{app.id}/screenshot") as r:
            (out / f"{count:02}-{name}.png").write_bytes(base64.b64decode(json.load(r)["value"]))


def text():
    return app.js("return document.body.innerText;")


def see(what, secs=20):
    """Espera a que salga `what` en la página."""
    end = time.time() + secs
    while what not in text():
        if time.time() > end:
            shot("fallo")
            sys.exit(f"MAL: no sale «{what}». En la página:\n{text()[-1500:]}")
        time.sleep(0.1)
    print("bien:", what.replace("\n", " "))


def click(label, within="body", last=False):
    ok = app.js(
        """const all = [...document.querySelectorAll(arguments[1] + " button, " + arguments[1] + " .game")].filter((b) => b.offsetParent !== null && !b.disabled);
        const hit = all.filter((b) => b.innerText.trim() === arguments[0] || b.getAttribute("aria-label") === arguments[0]);
        const some = hit.length ? hit : all.filter((b) => b.innerText.includes(arguments[0]));
        const b = arguments[2] ? some.at(-1) : some[0];
        if (b) b.click();
        await new Promise((r) => setTimeout(r, 350));
        return !!b;""",
        label, within, last,
    )
    if not ok:
        shot("fallo")
        sys.exit(f"MAL: no hay ningún botón «{label}». En la página:\n{text()[-1500:]}")


def control(what):
    urllib.request.urlopen(f"{site}/@control/{what}").read()


ITCH = ".view.active"
try:
    app = App(lab, os.path.abspath(sys.argv[1]))
    see("Instaladas", 30)
    app.js("await until(() => !document.querySelector('#splash:not(.out)')); return 1;")
    click("itch.io", ".tabs")
    see("Juego Gratis")
    see("cualquiera puede subir uno")
    shot("portada")
    click("Todos", ITCH)
    see("Todos los juegos")
    shot("lista")
    click("Juego Gratis", ITCH)
    see("Sin firma")
    see("Una prueba que se instala y se abre.")
    shot("ficha")
    click("Instalar", ".detail")
    see("butler, su instalador oficial")
    shot("butler")
    click("Descargar y seguir", ".dialog")
    see("Entrar con una clave de API", 90)
    shot("cuenta")
    key = """const i = document.querySelector(".dialog input[type=password]"); i.value = arguments[0]; i.dispatchEvent(new Event("input", { bubbles: true })); await frame(); document.querySelector(".dialog form button.tonal").click(); return 1;"""
    app.js(key, "mala")
    see("itch.io no acepta esa clave")
    shot("clave-mala")
    app.js(key, "prueba-1")
    see("juego-v1-linux.zip")
    see("Se abrirá aislado")
    shot("instalar")
    click("Instalar", ".dialog", True)
    see("Instalado: Juego Gratis", 60)
    see("Jugar")
    shot("instalado")
    click("Jugar", ".detail")
    seen = home / ".local/share/linux-store/itch/datos/101/visto.txt"
    lab.wait(seen.exists, "que se abra el juego")
    time.sleep(0.3)
    assert "version=1" in seen.read_text(), seen.read_text()
    print("bien: se abre")
    click("Opciones de Juego Gratis", ".detail")
    see("Abrir aislado")
    shot("opciones")
    click("Cancelar", ".dialog")
    click("Instaladas", ".tabs")
    see("Juegos de itch.io")
    shot("instaladas")

    control("actualizar")
    time.sleep(6)
    click("Actualizaciones", ".tabs")
    lab.wait(lambda: "Comprobando" not in text(), "que mire las actualizaciones", 90)
    click("Comprobar", ITCH)
    see("No llevan firma: vienen de la misma página", 90)
    shot("actualizaciones")
    click("Actualizar: Juego Gratis", ITCH)
    see("Actualizado: Juego Gratis", 60)
    print("bien: actualiza")

    # itch.io cambia: se avisa, y lo de antes sigue a la vista.
    control("romper")
    click("itch.io", ".tabs")
    click("Volver", ".detail")
    click("Herramientas", ITCH)
    see("Herramientas para crear juegos")  # ya la tenía guardada
    click("Juegos", ITCH)
    click("Acción", ITCH)
    see("itch.io ha cambiado")
    see("El resto de la tienda no se ve afectado")
    see("Abrir la versión web")
    assert "Buscando un arreglo" not in text() or not time.sleep(3) and "Buscando un arreglo" not in text(), "se queda buscando"
    shot("roto")
    click("Explorar", ".tabs")
    app.js("await until(() => document.querySelector('.view.active .browse')); return 1;")
    print("bien: lo demás sigue")
    # Sin RSS ni data.json: sale de las páginas, sin avisos.
    control("sin-rss")
    click("itch.io", ".tabs")
    click("Reintentar", ITCH)
    see("Juego Gratis")
    assert "itch.io ha cambiado" not in text()
    click("Juego de Pago", ITCH)
    see("Hay que comprarlo.")
    click("Volver", ".detail")
    print("bien: plan B")
    control("arreglar")
    fake.terminate()
    fake.wait()
    click("Estrategia", ITCH)
    see("Sin conexión con itch.io")
    shot("sin-conexion")

    # Quitar la tienda: la pestaña se va, lo instalado se queda.
    click("Menú y ajustes")
    app.js("""const c = [...document.querySelectorAll(".dialog input[type=checkbox]")].find((x) => x.getAttribute("aria-label") === "Mostrar itch.io"); c.click(); await new Promise((r) => setTimeout(r, 400)); c.scrollIntoView(); return 1;""")
    see("tus juegos siguen en Instaladas")
    shot("quitar-tienda")
    click("Quitar de la tienda", ".dialog")
    click("Listo", ".dialog")
    assert "itch.io" not in app.js("return document.querySelector('.tabs').innerText;"), "la pestaña sigue"
    click("Instaladas", ".tabs")
    see("Juegos de itch.io")
    click("Desinstalar Juego Gratis", ITCH)
    see("Se borra la carpeta del juego")
    shot("quitar")
    click("Desinstalar", ".dialog", True)
    see("Desinstalado: Juego Gratis", 40)
    assert not list((home / ".local/share/applications").glob("linux-store-itch-*")), "queda el lanzador"
    print("TODO BIEN")
finally:
    fake.terminate()
    if app:
        app.close()
    lab.close()
