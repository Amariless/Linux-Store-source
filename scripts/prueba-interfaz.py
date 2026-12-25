#!/usr/bin/env python3
"""Prueba en la app de verdad lo que es común a todas las tiendas: la lista de
deseados (con cada tienda, sin conexión y tras cerrar la app) y ampliar la
portada. Pantalla invisible, carpeta personal de prueba y un itch.io de mentira:
no toca nada tuyo. Usa el catálogo de Flathub de verdad.

    python3 scripts/prueba-interfaz.py RUTA/linux-store [CARPETA_DE_CAPTURAS]
"""
import json
import os
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from pasos import Lab, Steps, fake_itch  # noqa: E402

lab = Lab(False)
lab.new_home()
home = pathlib.Path(lab.env["HOME"])
conf = home / ".config/linux-store"
(conf / "settings.json").write_text(json.dumps({"flatpak_scope": "user", "welcomed": True, "language": "es"}))
fake, site = fake_itch(conf)
s = Steps(lab, os.path.abspath(sys.argv[1]), sys.argv[2] if len(sys.argv) > 2 else None)
WISHES = home / ".local/share/linux-store/deseados.json"
saved = lambda: json.loads(WISHES.read_text())  # noqa: E731

# El corazón de una tarjeta sale al pasar por ella.
HEART = """const c = [...document.querySelectorAll(".view.active .wished")].find((x) => x.innerText.includes(arguments[0]) && x.offsetParent);
c.dispatchEvent(new MouseEvent("mouseenter")); await frame(); await frame(); const h = c.querySelector(".heart"); h.click(); await new Promise((r) => setTimeout(r, 700)); return h.getAttribute("aria-pressed");"""


def wishes():
    # --- Deseados: guardar desde tarjeta y desde ficha, en cada tienda.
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


try:
    s.open()
    wishes()
    print("TODO BIEN")
finally:
    fake.terminate()
    s.close()
    lab.close()
