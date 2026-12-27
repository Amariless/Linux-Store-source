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
keep_pictures(lab, {f"{IMG}/foto.png": (240, 240)} | {f"{IMG}/{g}.png": (315, 250) for g in ("juego-gratis", "juego-de-pago", "juego-en-oferta", "solo-windows", "caro-solo-windows", "precio-canadiense", "juego-subido")})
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
    # Con las listas de hace unas horas: salen al momento y se piden por detrás.
    old = time.time() - 5 * 3600
    for f in (cache / "itch").iterdir():
        os.utime(f, (old, old))
    n = len(json.loads(control("peticiones")))
    s.open()
    click("itch.io", ".tabs")
    see("Acción")
    cards()
    lab.wait(lambda: any(".xml" in x for x in json.loads(control("peticiones"))[n:]), "que ponga las listas al día")
    shot("guardados")
    assert "Juego Gratis" in cards() and "Juego en Oferta" not in cards(), cards()
    click("Quitar filtros", ITCH)
    assert "Juego en Oferta" in cards()
    # Este género tiene otra dirección, y al redirigir se pierde la página.
    genre("visual novel")
    cards()
    for _ in range(3):
        bottom()
    assert len(cards()) == 80 == len(set(cards())), len(cards())
    click("Quitar filtros", ITCH)
    print("bien: géneros")


def bottom():
    s.js("const p = document.querySelector('.view.active .page') ?? document.querySelector('.view.active'); p.scrollTop = 1e6; await new Promise((r) => setTimeout(r, 500)); return 1;")


def ratings():
    """La nota sale en las tarjetas, y se puede filtrar por ella."""
    cards()
    s.js("await until(() => [...document.querySelectorAll('.view.active .grid .game')].some((c) => c.innerText.includes('Juego Gratis') && c.innerText.includes('4,8'))); return 1;")
    assert "(1" in s.js("return [...document.querySelectorAll('.view.active .grid .game')].find((c) => c.innerText.includes('Juego Gratis')).querySelector('.votes').innerText;")
    shot("notas")
    filters("Nota")
    shot("filtro-de-nota")
    click("4 o más", ".popover")
    s.key("Escape")
    assert cards() == ["Juego Gratis", "Juego en Oferta"], cards()
    filters("Nota")
    click("4,5 o más", ".popover")
    s.key("Escape")
    assert cards() == ["Juego Gratis"], cards()
    see("★ 4,5 o más")
    shot("por-nota")
    click("Quitar filtros", ITCH)
    # Se mira una vez por juego, no cada vez que sale.
    # La de «Juego Gratis» venía en la lista de mejor valorados.
    asked = json.loads(control("peticiones"))
    n = [asked.count(f"/autora/{x}") for x in ("juego-gratis", "juego-en-oferta")]
    assert n == [0, 1], f"las notas se piden {n} veces"
    print("bien: notas")


def authors():
    """Al pulsar el autor de una ficha sale todo lo suyo."""
    click("Juego Gratis", ITCH)
    click("de Autora", ".detail")
    see("Todo lo de autora")
    v = cards()
    assert {"Juego Gratis", "Juego de Pago", "Juego Subido"} <= set(v) and "Solo Windows" not in v and "Relleno 1" not in v, v
    # Su página no dice cuáles son para adultos: se mira juego a juego.
    s.js("await until(() => document.querySelectorAll('.view.active .cover.veil .mark').length === 1); return 1;")
    assert s.js(VEIL, "Juego Subido"), "la portada se ve"
    shot("autor")
    see("más que no cumplen los filtros (Linux)")
    click("Todos", ITCH)
    see("Todos los juegos")
    assert "Relleno 1" in cards()
    print("bien: autores")


def failures():
    """Un tropiezo de itch.io no se nota; si sigue mal, se dice y queda apuntado."""
    control("tropezar")
    genre("horror")
    assert cards() == ["Juego de Pago", "Juego en Oferta"], cards()
    assert "no funciona ahora" not in text()
    control("caer")
    genre("puzles")
    see("itch.io no funciona ahora")
    see("Abrir la versión web")
    shot("no-funciona")
    log = home / ".local/state/linux-store/registro.log"
    kept = log.read_text()
    assert "HTTP 503" in kept and "tag-puzzle" in kept, kept[-800:]
    click("Abrir el registro", ITCH)
    opened(".local/state/linux-store")
    control("arreglar")
    click("Reintentar", ITCH)
    see("Juego en Oferta")
    click("Quitar filtros", ITCH)
    print("bien: fallos")


VEIL = """const c = [...document.querySelectorAll(".view.active .game")].find((x) => x.innerText.includes(arguments[0])); return c ? !!c.querySelector(".cover.veil") : null;"""


def adults():
    """Para adultos: se pregunta antes, y se puede cambiar."""
    assert "Juego Subido" not in cards()
    genre("adult")
    see("Ahora salen con la portada tapada.")
    assert "Juego Subido" not in text()
    shot("adultos-pregunta")
    click("Con la portada tapada", ITCH)
    assert cards() == ["Juego Subido"], cards()
    assert s.js(VEIL, "Juego Subido"), "la portada se ve"
    shot("adultos-tapado")
    click("Juego Subido", ITCH)
    see("«Juego Subido» es para adultos")
    assert "Solo para mayores." not in s.js("return document.querySelector('.detail').innerText;")
    shot("adultos-ficha")
    click("Volver", ".detail .ask")
    click("Juego Subido", ITCH)
    click("Mostrar solo este juego", ".detail")
    see("Solo para mayores.")
    click("Volver", ".detail")
    assert s.js(VEIL, "Juego Subido") is False, "sigue tapado"
    click("Menú y ajustes")
    click("itch.io", "[role=tablist]")
    see("Has permitido ver 1 juego.")
    s.js("""[...document.querySelectorAll(".dialog button")].find((b) => b.innerText === "Volver a taparlos").scrollIntoView({ block: "center" }); return 1;""")
    shot("adultos-ajustes")
    click("Volver a taparlos", ".dialog")
    assert s.js(VEIL, "Juego Subido"), "ya no se tapa"
    click("Ocultar", ".dialog")
    click("Cerrar", ".sheet")
    see("Ahora están ocultos.")
    click("Quitar filtros", ITCH)
    genre("adult")
    see("Ahora están ocultos.")
    click("Mostrarlos todos", ITCH)
    assert cards() == ["Juego Subido"] and s.js(VEIL, "Juego Subido") is False
    click("Menú y ajustes")
    click("itch.io", "[role=tablist]")
    click("Tapar la portada", ".dialog")
    click("Cerrar", ".sheet")
    # Ya lo ha decidido: no se vuelve a preguntar.
    assert cards() == ["Juego Subido"] and s.js(VEIL, "Juego Subido")
    click("Quitar filtros", ITCH)
    print("bien: para adultos")


def control(what):
    return urllib.request.urlopen(f"{site}/@control/{what}").read()


ITCH = ".view.active"
try:
    s.open()
    click("itch.io", ".tabs")
    see("Juego Gratis")
    see("cualquiera puede subir uno")
    shot("portada")
    bottom()
    shot("ver-todos")
    click("Ver todos los juegos", ITCH)
    see("Todos los juegos")
    shot("lista")
    filtering()
    ratings()
    adults()
    authors()
    failures()
    # Sin cuenta solo se busca por género, y se dice.
    s.fill("header input", "Puzles")
    s.key("Enter")
    see("Sin entrar en itch.io solo se puede buscar por género.")
    s.js("""document.querySelector("header input").blur(); return 1;""")
    click("Todos", ITCH)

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
    folder = json.loads((home / ".local/share/linux-store/itch/juegos.json").read_text())[0]["folder"]
    click("Abrir la carpeta de Juego Gratis", ".detail")
    opened(folder)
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
    # Con la cuenta se busca por nombre y, si lo buscado es un género (también
    # con su nombre traducido), detrás va lo suyo. Los filtros siguen valiendo.
    s.fill("header input", "Puzles")
    s.key("Enter")
    see("Resultados en itch.io")
    assert cards() == ["Juego en Oferta"], cards()
    s.fill("header input", "juego de")
    s.key("Enter")
    see("Lo que itch.io encuentra con ese nombre.")
    assert cards() == ["Juego de Pago"], cards()
    shot("busqueda")
    # De los que no se sabía nada también se mira si son para adultos.
    s.fill("header input", "subido")
    s.key("Enter")
    assert cards() == ["Juego Subido"], cards()
    s.js("await until(() => document.querySelector('.view.active .cover.veil .mark')); return 1;")
    s.fill("header input", "relleno")
    s.key("Enter")
    cards()
    for _ in range(4):
        bottom()
    assert len(cards()) == 80 == len(set(cards())), len(cards())
    s.fill("header input", "juego de")
    s.key("Enter")
    assert cards() == ["Juego de Pago"], cards()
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
    (home / "abierto.txt").write_text("")
    click("Abrir la carpeta de Juego Gratis", ".view.active")
    opened(folder)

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
    click("Tiendas", "[role=tablist]")
    s.js("""const c = [...document.querySelectorAll(".dialog input[type=checkbox]")].find((x) => x.getAttribute("aria-label") === "Mostrar itch.io"); c.click(); await new Promise((r) => setTimeout(r, 400)); c.scrollIntoView(); return 1;""")
    see("tus juegos siguen en Instaladas")
    shot("quitar-tienda")
    click("Quitar de la tienda", ".dialog")
    click("Cerrar", ".sheet")
    assert "itch.io" not in s.js("return document.querySelector('.tabs').innerText;"), "la pestaña sigue"
    click("Instaladas", ".tabs")
    see("Juegos de itch.io")
    click("Desinstalar Juego Gratis", ITCH)
    see("Se borra la carpeta del juego")
    shot("quitar")
    click("Desinstalar", ".dialog", True)
    see("Desinstalado: Juego Gratis", 40)
    assert not list((home / ".local/share/applications").glob("linux-store-itch-*")), "queda el lanzador"
    kept = (home / ".local/state/linux-store/registro.log").read_text()
    assert "prueba-1" not in kept and str(home) not in kept, "el registro enseña de más"
    print("TODO BIEN")
finally:
    fake.terminate()
    s.close()
    lab.close()
