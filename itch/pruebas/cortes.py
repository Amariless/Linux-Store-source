#!/usr/bin/env python3
"""Lo que pasa cuando algo se corta o falla a mitad: cerrar la ventana durante
una instalación, matar la app mientras instala o actualiza, quitar un juego con
carpetas de solo lectura y que itch.io falle al buscar por nombre. Con la app de
verdad, el itch.io de mentira, una clave inventada y una carpeta personal de
prueba: no toca nada tuyo.

    python3 itch/pruebas/cortes.py RUTA/linux-store [CARPETA_DE_CAPTURAS]

Baja butler (10 MB) de itch.io. Hace falta lo mismo que para benchmark.py.
"""
import json
import os
import pathlib
import signal
import sys
import time
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from pasos import Lab, Steps, fake_browser, fake_itch  # noqa: E402

lab = Lab(False)
lab.new_home()
home = pathlib.Path(lab.env["HOME"])
conf = home / ".config/linux-store"
(conf / "settings.json").write_text(json.dumps({"flatpak_scope": "user", "welcomed": True, "language": "es"}))
fake, site = fake_itch(conf)
fake_browser(lab)
s = Steps(lab, os.path.abspath(sys.argv[1]), sys.argv[2] if len(sys.argv) > 2 else None)
shot, text, see, gone, click = s.shot, s.text, s.see, s.gone, s.click
KEY = "prueba-inventada-123"
BASE = home / ".local/share/linux-store/itch"
VIEW = ".view.active"


def control(what):
    return urllib.request.urlopen(f"{site}/@control/{what}").read()


def games():
    p = BASE / "juegos.json"
    return json.loads(p.read_text()) if p.exists() else []


def folders():
    return sorted(p.name for p in (BASE / "juegos").iterdir() if p.name != "downloads")


def kill():
    """Como un apagón: sin avisar a nadie."""
    os.kill(s.app.pid, signal.SIGKILL)
    s.close()


def ended(pid, secs):
    lab.wait(lambda: not os.path.exists(f"/proc/{pid}"), "que se cierre sola", secs)
    s.close()


def search(what):
    s.fill("header input", what)
    s.key("Enter")
    s.js("await until(() => !document.querySelector('.view.active .skeleton') && document.querySelector('.view.active .grid .title, .view.active .empty')); await new Promise((r) => setTimeout(r, 300)); return 1;")
    return s.js("return [...document.querySelectorAll('.view.active .grid .title')].map((e) => e.textContent);")


def names():
    """Buscar por nombre: si falla, se busca por género y se dice, sin romper nada."""
    assert search("relleno 1")[:1] == ["Relleno 1"]
    for how in ("503", "html", "otra", "sin", "clave"):
        control(f"buscar-{how}")
        # «Horror» es un género; lo otro, no: se pide igual, como sin cuenta.
        n = len(json.loads(control("peticiones")))
        got = search("horror")
        assert got == ["Juego de Pago", "Juego en Oferta"], (how, got)
        see("No se ha podido buscar por nombre.")
        search("nada de esto")
        see("No se ha podido buscar por nombre.")
        asked = json.loads(control("peticiones"))[n:]
        # Después ya la tiene guardada.
        assert how != "503" or any("tag-nada-de-esto" in p for p in asked), (how, asked)
        assert KEY not in s.js("return document.documentElement.outerHTML;"), f"la clave sale en la página ({how})"
        if how == "503":
            shot("busqueda-falla")
        control("arreglar")
        s.js("""document.querySelector("header input").blur(); return 1;""")
        click("Todos", VIEW)
    assert search("relleno 2")[:1] == ["Relleno 2"], "no se recupera"
    print("bien: la búsqueda por nombre falla sin romper nada")


try:
    s.open()
    click("itch.io", ".tabs")
    see("Entrar en itch.io")
    click("Entrar en itch.io", VIEW)
    see("butler, su instalador oficial")
    click("Descargar y seguir", ".dialog")
    see("Entrar con una clave de API", 90)
    s.js("""const i = document.querySelector(".dialog input[type=password]"); i.value = arguments[0]; i.dispatchEvent(new Event("input", { bubbles: true })); await frame(); document.querySelector(".dialog form button.tonal").click(); return 1;""", KEY)
    s.js("await until(() => !document.querySelector('.dialog')); return 1;")
    see("Tu biblioteca")
    names()

    # Se corta una instalación: al volver no queda nada de ella.
    control("lento")
    click("Destacados", VIEW)
    see("Juego Gratis")
    click("Juego Gratis", VIEW)
    click("Instalar", ".detail")
    see("juego-v1-linux.zip")
    click("Instalar", ".dialog", True)
    see("Descargando e instalando", 40)
    time.sleep(2)
    assert folders(), "aún no ha empezado"
    kill()
    assert folders() and not games()
    s.open()
    lab.wait(lambda: not folders() and not list((BASE / "a-medias").iterdir()), "que quite lo que quedó a medias", 60)
    assert not list((BASE / "juegos/downloads").glob("*/*")), "queda lo descargado"
    print("bien: una instalación cortada no deja restos")

    # Cerrar con algo en marcha: pregunta, y se cierra al terminar.
    click("itch.io", ".tabs")
    see("Juego Gratis")
    click("Juego Gratis", VIEW)
    click("Instalar", ".detail")
    see("juego-v1-linux.zip")
    click("Instalar", ".dialog", True)
    see("Descargando e instalando", 40)
    click("Cerrar", ".titlebar")
    see("Aún hay algo en marcha")
    shot("cerrar")
    click("Seguir aquí", ".dialog")
    gone("Aún hay algo en marcha")
    click("Cerrar", ".titlebar")
    pid = s.app.pid
    click("Cerrar al terminar", ".dialog")
    assert not games(), "ya había terminado: la prueba no vale"
    ended(pid, 60)
    assert [g["title"] for g in games()] == ["Juego Gratis"], games()
    print("bien: se cierra al terminar, y ha terminado")

    # Se corta una actualización: se dice, y se arregla actualizando.
    control("actualizar")
    time.sleep(5)
    s.open()
    click("Actualizaciones", ".tabs")
    lab.wait(lambda: "Comprobando" not in text(), "que mire las actualizaciones", 90)
    click("Comprobar", VIEW)
    see("No llevan firma: vienen de la misma página", 90)
    click("Actualizar: Juego Gratis", VIEW)
    see("Descargando e instalando", 40)
    time.sleep(1)
    kill()
    control("arreglar")
    s.open()
    click("Instaladas", ".tabs")
    see("Juegos de itch.io")
    see("A medias")
    shot("a-medias")
    click("Actualizaciones", ".tabs")
    lab.wait(lambda: "Comprobando" not in text(), "que mire las actualizaciones", 90)
    click("Comprobar", VIEW)
    see("No llevan firma: vienen de la misma página", 90)
    click("Actualizar: Juego Gratis", VIEW)
    see("Actualizado: Juego Gratis", 60)
    folder = pathlib.Path(games()[0]["folder"])
    assert "version 2" in next(folder.rglob("LEEME.txt")).read_text()
    click("Instaladas", ".tabs")
    gone("A medias")
    print("bien: una actualización cortada se arregla")

    # Un juego con carpetas de solo lectura también se quita.
    (folder / "fijo/dentro").mkdir(parents=True)
    (folder / "fijo").chmod(0o555)
    click("Desinstalar Juego Gratis", VIEW)
    see("Se borra la carpeta del juego")
    click("Desinstalar", ".dialog", True)
    see("Desinstalado: Juego Gratis", 40)
    assert not folder.exists() and not games()
    print("bien: se quita aunque tenga carpetas de solo lectura")

    # La clave solo está donde la guarda butler.
    s.close()
    seen = [str(p.relative_to(home)) for p in home.rglob("*") if p.is_file() and not p.is_symlink() and KEY.encode() in p.read_bytes()]
    assert seen and all("butler" in p for p in seen), seen
    print("bien: la clave solo está en", seen)
    print("TODO BIEN")
finally:
    fake.terminate()
    s.close()
    lab.close()
