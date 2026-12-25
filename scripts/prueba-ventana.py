#!/usr/bin/env python3
"""Abre la app en pantallas invisibles de varios tamaños y mira que la ventana
quepa entera, que nada se salga por los lados y que las pestañas se lean.
No toca nada tuyo.

    python3 scripts/prueba-ventana.py RUTA/linux-store [CARPETA_DE_CAPTURAS]
"""
import json
import os
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from pasos import Lab, Steps  # noqa: E402

PANEL = 44  # el de KDE, que en Wayland no se anuncia
# Tamaño y escala de cada pantalla. Con dos no se sabe en cuál se abre: tiene
# que caber en la que menos sitio tiene.
SCREENS = [((1366, 768), [1]), ((1280, 720), [1]), ((1024, 768), [1]), ((1920, 1080), [1.5]), ((1920, 1080), [1]), ((3840, 2160), [2]), ((808, 612), [1]), ((1920, 1080), [1, 1.5])]
bad = 0
for size, scales in SCREENS:
    scale = max(scales)
    lab = Lab(False, size, scales)
    lab.new_home()
    conf = pathlib.Path(lab.env["HOME"]) / ".config/linux-store"
    (conf / "settings.json").write_text(json.dumps({"flatpak_scope": "user", "welcomed": True, "language": "es"}))
    s = Steps(lab, os.path.abspath(sys.argv[1]), sys.argv[2] if len(sys.argv) > 2 else None)
    try:
        s.open()
        s.js("await until(() => document.querySelector('.home .app-card')); return 1;")
        v = s.js("""const t = document.querySelector(".titlebar"); const cut = [...t.querySelectorAll(".tabs button")].filter((b) => [b, ...b.querySelectorAll("span")].some((x) => x.scrollWidth > x.clientWidth + 1 && x.clientWidth)).map((b) => b.innerText);
        const p = document.querySelector(".view.active .page") ?? document.querySelector(".view.active");
        return { w: innerWidth, h: innerHeight, sw: screen.width, sh: screen.height, bar: t.scrollWidth - t.clientWidth, side: p.scrollWidth - p.clientWidth, cut };""")
        room = (size[0] / scale, size[1] / scale - PANEL)
        ok = v["w"] <= room[0] and v["h"] <= room[1] and v["bar"] <= 0 and v["side"] <= 0
        bad += not ok
        print("bien" if ok else "MAL", f"{size[0]}x{size[1]} al {" y ".join(f"{x * 100:.0f}" for x in scales)} %: ventana de {v['w']}x{v['h']} en {room[0]:.0f}x{room[1]:.0f}", v)
        s.shot(f"ventana-{size[0]}x{size[1]}-{scale}-{len(scales)}")
        s.click("itch.io", ".tabs")
        s.js("await until(() => document.querySelector('.view.active .game, .view.active .empty')); return 1;")
        s.shot(f"itch-{size[0]}x{size[1]}-{scale}-{len(scales)}")
    finally:
        s.close()
        lab.close()
sys.exit("MAL" if bad else print("TODO BIEN"))
