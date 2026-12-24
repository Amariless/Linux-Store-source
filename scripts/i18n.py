#!/usr/bin/env python3
"""Catálogos de traducción de Linux Store.

La clave de cada texto es el propio texto en español, tal como aparece en el
código: t(), tn() y tk() en la interfaz, y tr!() / tk!() en el backend. Cada idioma tiene src/locales/<código>.json.

  python3 scripts/i18n.py keys     lista todos los textos del código
  python3 scripts/i18n.py check    qué falta o sobra en cada idioma y si los
                                   {marcadores} coinciden (sale con error si
                                   hay problemas)
  python3 scripts/i18n.py prune    quita de los catálogos lo que ya no se usa
  python3 scripts/i18n.py new CÓDIGO NOMBRE
                                   crea src/locales/CÓDIGO.json para traducir
                                   los valores (con el inglés de partida)
  python3 scripts/i18n.py add CÓDIGO ARCHIVO
                                   añade a un catálogo los textos de otro JSON
"""

import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
LOCALES = ROOT / "src" / "locales"
NAME = "_name"

STR = r'"((?:[^"\\]|\\.)*)"'
PATTERNS = [
    re.compile(r"(?<![\w.])t\(\s*" + STR),
    re.compile(r"(?<![\w.])tk\(\s*" + STR),
    re.compile(r"(?<![\w.])tn\([^,]+,\s*" + STR + r"\s*,\s*" + STR),
    re.compile(r"\btr!\(\s*" + STR),
    re.compile(r"\btk!\(\s*" + STR),
]


def unescape(s: str) -> str:
    return json.loads(f'"{s}"')


def keys() -> list[str]:
    found: dict[str, None] = {}
    files = [f for d in ("src", "itch", "curseforge") for x in ("svelte", "ts") for f in (ROOT / d).rglob(f"*.{x}")]
    files += [f for d in ("src-tauri/src", "itch", "curseforge") for f in (ROOT / d).rglob("*.rs")]
    for f in sorted(files):
        text = f.read_text(encoding="utf-8")
        if f.suffix == ".rs":
            # Los tests no muestran nada al usuario.
            text = text.split("#[cfg(test)]")[0]
        for p in PATTERNS:
            for m in p.finditer(text):
                for g in m.groups():
                    if g is not None:
                        found[unescape(g)] = None
    return list(found)


def markers(s) -> set[str]:
    if isinstance(s, dict):
        return set().union(*(markers(v) for v in s.values()))
    return set(re.findall(r"\{(\w+)\}", s))


def load(code: str) -> dict:
    return json.loads((LOCALES / f"{code}.json").read_text(encoding="utf-8"))


def save(code: str, cat: dict) -> None:
    (LOCALES / f"{code}.json").write_text(json.dumps(cat, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")


def main() -> int:
    cmd = sys.argv[1] if len(sys.argv) > 1 else "check"
    ks = keys()
    if cmd == "keys":
        print(json.dumps(ks, ensure_ascii=False, indent=1))
        return 0
    if cmd == "new":
        code, name = sys.argv[2:4]
        path = LOCALES / f"{code}.json"
        if path.exists():
            sys.exit(f"{path} ya existe")
        save(code, {NAME: name, **{k: v for k, v in load("en").items() if k != NAME}})
        print(f"{path}: traduce los valores, no las claves, y deja los {{marcadores}} igual")
        return 0
    if cmd == "add":
        code = sys.argv[2]
        save(code, {**load(code), **json.loads(pathlib.Path(sys.argv[3]).read_text(encoding="utf-8"))})
        return 0
    bad = 0
    for f in sorted(LOCALES.glob("*.json")):
        cat = load(f.stem)
        missing = [k for k in ks if k not in cat]
        extra = [k for k in cat if k not in ks and k != NAME]
        wrong = [k for k in ks if k in cat and markers(cat[k]) - markers(k)]
        if cmd == "prune" and extra:
            for k in extra:
                del cat[k]
            save(f.stem, cat)
            print(f"{f.stem}: {len(extra)} quitadas")
            continue
        print(f"{f.stem}: {len(ks) - len(missing)}/{len(ks)}" + (f", sobran {len(extra)}" if extra else ""))
        for k in missing[:5]:
            print(f"   falta: {k[:90]}")
        for k in wrong:
            print(f"   marcadores distintos: {k[:90]}")
        bad += len(missing) + len(wrong)
    return 1 if bad and cmd == "check" else 0


if __name__ == "__main__":
    sys.exit(main())
