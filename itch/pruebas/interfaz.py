#!/usr/bin/env python3
"""Usa la app de verdad con el itch.io de mentira y mira que la pestaña haga lo
que debe: listas, ficha, entrar, instalar, abrir, actualizar, quitar y avisar
cuando itch.io cambia. Todo en una pantalla invisible y con una carpeta
personal de prueba (las de scripts/benchmark.py): no toca nada tuyo.

    python3 itch/pruebas/interfaz.py RUTA/linux-store [CARPETA_DE_CAPTURAS]

Baja butler (10 MB) de itch.io. Hace falta lo mismo que para benchmark.py.
"""
import json
import os
import pathlib
import sys
import time
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from pasos import Lab, Steps, fake_browser, fake_itch, keep_pictures  # noqa: E402

lab = Lab(False)
lab.new_home()
home = pathlib.Path(lab.env["HOME"])
conf = home / ".config/linux-store"
(conf / "settings.json").write_text(json.dumps({"flatpak_scope": "user", "welcomed": True, "language": "es"}))
fake, site = fake_itch(conf)
opened = fake_browser(lab)
s = Steps(lab, os.path.abspath(sys.argv[1]), sys.argv[2] if len(sys.argv) > 2 else None)
shot, text, see, gone, click = s.shot, s.text, s.see, s.gone, s.click


IMG = "https://img.itch.zone/prueba"
keep_pictures(lab, {f"{IMG}/foto.png": (240, 240)} | {f"{IMG}/{g}.png": (315, 250) for g in ("juego-gratis", "juego-de-pago", "juego-en-oferta", "solo-windows", "caro-solo-windows", "precio-canadiense")})
# Las etiquetas se miraron hace un mes: toca ponerlas al día.
cache = home / ".cache/linux-store"
cache.mkdir(parents=True, exist_ok=True)
(cache / "itch-etiquetas.mirado").write_text("")
os.utime(cache / "itch-etiquetas.mirado", (time.time() - 30 * 86400,) * 2)


def cards():
    """Los títulos que se ven en la lista."""
    s.js("await until(() => !document.querySelector('.view.active .skeleton') && document.querySelector('.view.active .grid .title, .view.active .empty')); await new Promise((r) => setTimeout(r, 300)); return 1;")
    return s.js("return [...document.querySelectorAll('.view.active .grid .title')].map((e) => e.textContent);")


def filters(name):
    s.js("""const b = [...document.querySelectorAll(".view.active [aria-haspopup=dialog]")].find((x) => x.innerText.startsWith(arguments[0])); b.click(); await frame(); await frame(); return 1;""", name)


def genre(text):
    """Busca un género con el teclado y lo marca."""
    filters("Géneros")
    s.fill(".popover [role=combobox]", text)
    s.key("Enter")
    s.key("Escape")
    s.js("await until(() => !document.querySelector('.popover')); return 1;")


def filtering():
    # De fábrica, solo Linux.
    v = cards()
    assert "Juego Gratis" in v and not {"Solo Windows", "Juego en la Web", "Caro Solo Windows"} & set(v), v
    filters("Plataformas")
    shot("plataformas")
    click("Windows", ".popover")
    s.key("Escape")
    v = cards()
    assert {"Juego Gratis", "Solo Windows", "Caro Solo Windows"} <= set(v) and "Juego en la Web" not in v and len(v) == len(set(v)), v
    see("Lo que hay para Linux, Windows")
    shot("linux-y-windows")
    asked = json.loads(control("peticiones"))
    assert any("/games/platform-windows.xml" in x for x in asked) and not any("platform-linux/platform" in x for x in asked), asked
    filters("Plataformas")
    click("Cualquiera", ".popover")
    s.key("Escape")
    assert "Juego en la Web" in cards()
    click("Quitar filtros", ITCH)
    assert "Solo Windows" not in cards()
    print("bien: plataformas")

    filters("Precio")
    shot("precio")
    click("Gratis", ".popover")
    s.key("Escape")
    v = cards()
    assert "Juego Gratis" in v and "Juego de Pago" not in v, v
    filters("Precio")
    click("Todo", ".popover")
    s.fill(".popover input[inputmode=decimal]", "4,50")
    s.key("Escape")
    v = cards()
    assert "Juego Gratis" in v and "Precio Canadiense" in v and not {"Juego de Pago", "Juego en Oferta", "Relleno 8"} & set(v), v
    see("Hasta 4.5 $")
    # Al bajar se cargan más, y se dice lo que no se ve.
    for _ in range(4):
        s.js("const p = document.querySelector('.view.active .page') ?? document.querySelector('.view.active'); p.scrollTop = 1e6; await new Promise((r) => setTimeout(r, 500)); return 1;")
    see("más que no cumplen los filtros (Linux · Hasta 4.5 $)")
    v = cards()
    assert "Relleno 79" in v and len(v) == len(set(v)), v
    shot("maximo")
    click("Quitar filtros", ".view.active .active")
    print("bien: precio")

    filters("Géneros")
    s.js("await until(() => document.querySelectorAll('.popover [role=option]').length); return 1;")
    n = s.js("return document.querySelectorAll('.popover [role=option]').length;")
    assert n < 25, f"pinta {n} géneros de golpe"
    shot("generos")
    first = lambda: s.js("return document.querySelector('.popover [role=option]').innerText;")  # noqa: E731
    used = first()
    click("A-Z", ".popover")
    assert first() != used, used
    shot("generos-a-z")
    click("Más usados", ".popover")
    s.fill(".popover [role=combobox]", "terr")
    assert first() == "Terror", first()
    s.js("await until(() => { const i = document.querySelector('.popover [role=combobox]'); return document.activeElement === i; }); return 1;")
    s.fill(".popover [role=combobox]", "Etiqueta 650")
    see("Etiqueta 650", 30)  # traídas ahora: la app no las llevaba
    s.key("Escape")
    genre("horror")
    assert cards() == ["Juego de Pago", "Juego en Oferta"], cards()
    genre("accion")
    assert cards() == ["Juego de Pago"], cards()
    see("Terror + Acción")
    shot("dos-generos")
    assert any("/tag-action/tag-horror.xml" in x for x in json.loads(control("peticiones")))
    click("Quitar Terror", ".view.active .active")
    assert "Juego Gratis" in cards()
    genre("puzles")
    see("Nada que mostrar con estos filtros.")
    see("Linux · Acción · Puzles")
    shot("nada")
    click("Quitar Puzles", ".view.active .active")

    # Se guardan para la próxima vez (WebKit los escribe al cabo de un momento).
    cards()
    time.sleep(2)
    s.close()
    s.open()
    click("itch.io", ".tabs")
    see("Acción")
    cards()
    shot("guardados")
    assert "Juego Gratis" in cards() and "Juego en Oferta" not in cards(), cards()
    click("Quitar filtros", ITCH)
    assert "Juego en Oferta" in cards()
    print("bien: géneros")


def control(what):
    return urllib.request.urlopen(f"{site}/@control/{what}").read()


ITCH = ".view.active"
try:
    s.open()
    click("itch.io", ".tabs")
    see("Juego Gratis")
    see("cualquiera puede subir uno")
    shot("portada")
    click("Todos", ITCH)
    see("Todos los juegos")
    shot("lista")
    filtering()

    # De pago: se compra en el navegador. Sin sesión no se sabe si ya es suyo.
    click("Juego de Pago", ITCH)
    see("Comprar por $4.99")
    see("Probar la demo")
    see("Ya lo tengo: iniciar sesión")
    assert s.js("return [...document.querySelectorAll('.detail .acts button')].every((b) => b.innerText.trim() !== 'Instalar');"), "ofrece instalar uno de pago"
    shot("comprar")
    click("Comprar por $4.99", ".detail")
    opened("/autora/juego-de-pago/purchase")
    click("Volver", ".detail")
    click("Juego en Oferta", ITCH)
    see("Comprar por $5.00")
    see("−50 %")
    see("$10.00")
    shot("oferta")
    click("Volver", ".detail")

    # «Ya lo tengo» lleva a entrar; si no estaba, dice cómo comprarlo.
    click("Juego de Pago", ITCH)
    click("Ya lo tengo: iniciar sesión", ".detail")
    see("butler, su instalador oficial")
    shot("butler")
    click("Descargar y seguir", ".dialog")
    see("Entrar con una clave de API", 90)
    shot("cuenta")
    login = """const i = document.querySelector(".dialog input[type=password]"); i.value = arguments[0]; i.dispatchEvent(new Event("input", { bubbles: true })); await frame(); document.querySelector(".dialog form button.tonal").click(); return 1;"""
    s.js(login, "mala")
    see("itch.io no acepta esa clave")
    shot("clave-mala")
    s.js(login, "prueba-1")
    see("no está en la cuenta de Jugadora de Prueba")
    see("Mientras tanto puedes probar la demo.")
    see("Instalar la demo")
    shot("no-es-suyo")
    click("Cancelar", ".dialog")
    see("Comprar por $4.99")
    gone("Ya lo tengo")
    # Lo compra en el navegador y vuelve: ya se puede instalar.
    control("comprar")
    time.sleep(4.2)
    s.js("window.dispatchEvent(new Event('focus')); return 1;")
    see("Ya es tuyo")
    gone("Comprar por")
    shot("ya-es-suyo")
    click("Instalar", ".detail")
    see("pago-linux.zip")
    click("Cancelar", ".dialog")
    click("Volver", ".detail")
    click("Juego Gratis", ITCH)
    see("Sin firma")
    see("Una prueba que se instala y se abre.")
    shot("ficha")
    click("Instalar", ".detail")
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
    # El perfil: foto, nombre, página, compras y salir; y lo que es suyo.
    click("itch.io", ".tabs")
    click("Tu perfil de itch.io", ITCH)
    see("Jugadora de Prueba")
    see("@jugadora")
    see("Tu biblioteca")
    assert cards() == ["Juego de Pago"], cards()
    shot("perfil")
    click("Tu página pública", ITCH)
    opened("/jugadora")
    click("Tus compras", ITCH)
    opened("itch.io/my-purchases")
    click("Ampliar la foto", ITCH)
    s.js("await until(() => document.querySelector('.lightbox .full.show')); return 1;")
    s.key("Escape")
    s.js("await until(() => !document.querySelector('.lightbox')); return 1;")
    click("Cerrar sesión", ITCH)
    see("¿Cerrar la sesión de Jugadora de Prueba?")
    click("Cancelar", ITCH)
    # Se busca por género, también con su nombre traducido, y entre lo tuyo; lo
    # demás, en la búsqueda de su web. Los filtros siguen valiendo.
    s.fill("header input", "Puzles")
    s.key("Enter")
    see("Resultados en itch.io")
    assert cards() == ["Juego en Oferta"], cards()
    s.fill("header input", "juego de")
    s.key("Enter")
    see("lo tuyo que se llama así")
    assert cards() == ["Juego de Pago"], cards()
    shot("busqueda")
    n = len(json.loads(control("peticiones")))
    click("Buscar «juego de» en itch.io", ITCH)
    lab.wait(lambda: "/search?q=juego%20de" in json.loads(control("peticiones"))[n:], "que abra la búsqueda de itch.io")
    filters("Precio")
    click("Gratis", ".popover")
    s.key("Escape")
    see("Nada que mostrar con estos filtros.")  # se dice, no se esconde sin más
    see("Linux · Gratis")
    click("Quitar filtros", ITCH)
    s.js("""document.querySelector("header input").blur(); return 1;""")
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
    click("Herramientas", ITCH)
    see("Herramientas para crear juegos")  # ya la tenía guardada
    click("Juegos", ITCH)
    genre("2d")  # sin pedir todavía
    see("itch.io ha cambiado")
    see("El resto de la tienda no se ve afectado")
    see("Abrir la versión web")
    assert "Buscando un arreglo" not in text() or not time.sleep(3) and "Buscando un arreglo" not in text(), "se queda buscando"
    shot("roto")
    click("Explorar", ".tabs")
    s.js("await until(() => document.querySelector('.view.active .browse')); return 1;")
    print("bien: lo demás sigue")
    # Sin RSS ni data.json: sale de las páginas, sin avisos.
    control("sin-rss")
    click("itch.io", ".tabs")
    click("Reintentar", ITCH)
    see("Juego Gratis")
    assert "itch.io ha cambiado" not in text()
    click("Relleno 1", ITCH)
    see("Para que haya varias páginas.")
    click("Volver", ".detail")
    print("bien: plan B")
    control("arreglar")
    fake.terminate()
    fake.wait()
    genre("Etiqueta 003")
    see("Sin conexión con itch.io")
    shot("sin-conexion")

    # Quitar la tienda: la pestaña se va, lo instalado se queda.
    click("Menú y ajustes")
    s.js("""const c = [...document.querySelectorAll(".dialog input[type=checkbox]")].find((x) => x.getAttribute("aria-label") === "Mostrar itch.io"); c.click(); await new Promise((r) => setTimeout(r, 400)); c.scrollIntoView(); return 1;""")
    see("tus juegos siguen en Instaladas")
    shot("quitar-tienda")
    click("Quitar de la tienda", ".dialog")
    click("Listo", ".dialog")
    assert "itch.io" not in s.js("return document.querySelector('.tabs').innerText;"), "la pestaña sigue"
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
    s.close()
    lab.close()
