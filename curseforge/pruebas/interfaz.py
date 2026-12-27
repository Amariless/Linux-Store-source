#!/usr/bin/env python3
"""Usa la app de verdad con el CurseForge de mentira: apagada no pregunta nada;
al activarla con una clave se explora, se descarga, se actualiza y se quita; y
si CurseForge cambia, se avisa y lo demás sigue. Todo en una pantalla invisible
y con una carpeta personal de prueba (las de scripts/benchmark.py).

    python3 curseforge/pruebas/interfaz.py RUTA/linux-store [CARPETA_DE_CAPTURAS]

No necesita clave ni internet para lo de CurseForge.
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
fake = subprocess.Popen([sys.executable, ROOT / "curseforge/pruebas/cf_falso.py"], stdout=subprocess.PIPE, text=True)
site = fake.stdout.readline().strip()
conf = home / ".config/linux-store"
(conf / "curseforge.json").write_text(json.dumps({"api": site}))
(conf / "settings.json").write_text(json.dumps({"flatpak_scope": "user", "welcomed": True, "language": "es"}))
mods = home / ".minecraft/mods"
mods.mkdir(parents=True)
(home / ".minecraft/launcher_profiles.json").write_text("{}")
(mods / "mio.jar").write_text("de la persona")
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
        """const all = [...document.querySelectorAll(arguments[1] + " button")].filter((b) => b.offsetParent !== null && !b.disabled);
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
    with urllib.request.urlopen(f"{site}/@control/{what}") as r:
        return json.load(r)


def tabs():
    return app.js("return document.querySelector('.tabs').innerText;")


VIEW = ".view.active"
try:
    app = App(lab, os.path.abspath(sys.argv[1]))
    see("Instaladas", 30)
    app.js("await until(() => !document.querySelector('#splash:not(.out)')); return 1;")
    # Nada de la app cae en la protección (src/components/Safe.svelte) al abrir.
    app.js("await until(() => document.querySelector('.view.active .browse')); return 1;")
    # Apagada, como viene: ni pestaña, ni componentes, ni una consulta.
    assert "CurseForge" not in tabs()
    for t in ("Instaladas", "Actualizaciones", "Explorar"):
        click(t, ".tabs")
        assert "sigue funcionando" not in text(), t
    time.sleep(2)
    assert not app.js("return performance.getEntriesByType('resource').some((r) => /Curseforge|ModPage/.test(r.name));"), "carga la interfaz apagada"
    assert control("cuenta")["n"] == 0, "pregunta estando apagada"
    print("bien: apagada no hace nada")

    click("Menú y ajustes")
    click("Tiendas", "[role=tablist]")
    see("Provisional")
    app.js("[...document.querySelectorAll('.dialog .label')].find((x) => x.textContent === 'CurseForge').scrollIntoView({block: 'center'}); await new Promise((r) => setTimeout(r, 500)); return 1;")
    shot("ajustes")
    key = """const i = document.querySelector(".dialog input[type=password]"); i.value = arguments[0]; i.dispatchEvent(new Event("input", { bubbles: true })); await frame(); i.form.querySelector("button").click(); return 1;"""
    app.js(key, "una-clave-que-no-vale-para-nada-1234567890")
    app.js("await until(() => document.querySelector('.dialog .bad')); return 1;")
    print("bien:", app.js("return document.querySelector('.dialog .bad').innerText;"))
    assert "CurseForge" not in tabs()
    app.js(key, "clave-de-prueba-1234567890-1234567890")
    see("Cambiar la clave")
    shot("activada")
    click("Cerrar", ".sheet")

    click("CurseForge", ".tabs")
    see("CurseForge es provisional en Linux Store.")
    see("Mod de prueba")
    see("Solo en su web")
    shot("lista")
    click("Resource Packs", VIEW)
    click("Todo", VIEW)
    click("Cargar más", VIEW)
    app.js("await until(() => document.querySelectorAll('.view.active .mod').length === 60); return 1;")
    print("bien: carga más")
    app.js("""const i = document.querySelector(".titlebar .search input"); i.focus(); i.value = "prueba"; i.dispatchEvent(new Event("input", { bubbles: true })); await frame(); i.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })); return 1;""")
    see("1 resultado")
    click("Quitar la búsqueda", VIEW)
    see("Mod cerrado")
    click("Mod cerrado", VIEW)
    see("Su autor no permite descargarlo desde otras apps")
    assert not app.js("return [...document.querySelectorAll('.detail button')].some((b) => /^Descargar/.test(b.innerText.trim() || b.getAttribute('aria-label') || ''));"), "deja descargar lo cerrado"
    shot("cerrado")
    click("Volver", ".detail")
    click("Mod de prueba", VIEW)
    see("Sin firma")
    see("Descripción larga del mod 1.")
    see("Biblioteca común")
    assert not app.js("return document.querySelectorAll('.detail script, .detail img[src*=example]').length;"), "cuela lo de la descripción"
    shot("ficha")
    # Cada autor lleva a lo suyo, no a lo de los demás.
    click("Otra persona", ".detail")
    see("Todo lo de Otra persona")
    app.js("await until(() => document.querySelectorAll('.view.active .mod').length === 2); return 1;")
    shot("autor")
    click("Mod de prueba", VIEW)
    see("Descripción larga del mod 1.")
    click("Descargar prueba-1.0", ".detail")
    see("La carpeta del juego")
    see("Nunca se cambia ni se borra un archivo")
    shot("descargar")
    click("Descargar", ".dialog", True)
    lab.wait((mods / "prueba-1.0.jar").exists, "que se descargue", 30)
    see("Ya lo tienes:")
    shot("descargado")

    click("Instaladas", ".tabs")
    see("Archivos de CurseForge")
    see("prueba-1.0.jar")
    shot("instaladas")
    click("Actualizaciones", ".tabs")
    lab.wait(lambda: "Comprobando" not in text(), "que mire las actualizaciones", 90)
    click("Comprobar", VIEW)
    see("Solo se ofrecen versiones para lo mismo", 90)
    shot("actualizaciones")
    click("Actualizar: Mod de prueba", VIEW)
    lab.wait(lambda: sorted(p.name for p in mods.iterdir()) == ["mio.jar", "prueba-1.1.jar"], "que se actualice", 30)
    print("bien: actualiza")

    # CurseForge cambia: se avisa, y lo demás sigue.
    control("romper")
    click("CurseForge", ".tabs")
    if app.js("return !!document.querySelector('.detail');"):
        click("Volver", ".detail")
    click("Mods", VIEW)
    see("CurseForge ha cambiado")
    see("El resto de la tienda no se ve afectado")
    shot("roto")
    click("Explorar", ".tabs")
    app.js("await until(() => document.querySelector('.view.active .browse')); return 1;")
    print("bien: lo demás sigue")
    control("arreglar")
    click("CurseForge", ".tabs")
    app.js("await until(() => ![...document.querySelectorAll('.view.active .notice button')].some((b) => b.disabled)); return 1;")
    if "CurseForge ha cambiado" in text():
        click("Reintentar", VIEW)
    see("Mod de prueba")
    print("bien: se recupera")

    # Apagarla: la pestaña se va, lo descargado se queda y se puede quitar.
    click("Menú y ajustes")
    click("Tiendas", "[role=tablist]")
    see("Cambiar la clave")
    click("Borrar la clave", ".dialog")
    see("Pedir una clave")
    click("Cerrar", ".sheet")
    assert "CurseForge" not in tabs(), "la pestaña sigue"
    assert not (conf / "curseforge.clave").exists(), "queda la clave"
    fake.terminate()
    fake.wait()
    click("Instaladas", ".tabs")
    see("prueba-1.1.jar")
    click("Quitar prueba-1.1.jar", VIEW)
    see("El archivo va a la papelera")
    shot("quitar")
    click("Quitar", ".dialog", True)
    lab.wait(lambda: [p.name for p in mods.iterdir()] == ["mio.jar"], "que se quite", 20)
    assert (mods / "mio.jar").read_text() == "de la persona"
    kept = json.loads((conf / "settings.json").read_text())
    assert kept.get("curseforge") is False, kept
    print("TODO BIEN")
finally:
    fake.terminate()
    if app:
        app.close()
    lab.close()
