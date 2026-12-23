import { api, on } from "./api";
import { store } from "./store.svelte";

const media = window.matchMedia("(prefers-color-scheme: dark)");

function kebab(k: string): string {
  return k.replace(/_/g, "-").replace(/([a-z0-9])([A-Z])/g, "$1-$2").toLowerCase();
}

// ---------- Contraste ----------
// La paleta llega del sistema (Caelestia) y no la controlamos: algunos
// esquemas ponen el texto secundario o el acento por debajo de 4,5:1 sobre sus
// propias superficies. Tras aplicarla, cada color de texto se acerca un poco
// al blanco (tema oscuro) o al negro (claro) hasta que se lee bien.

type RGB = [number, number, number];

function parse(hex: string): RGB | null {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return null;
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}
function hex(c: RGB): string {
  return "#" + c.map((v) => Math.round(Math.min(255, Math.max(0, v))).toString(16).padStart(2, "0")).join("");
}
function mix(a: RGB, b: RGB, t: number): RGB {
  return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
}
function lum(c: RGB): number {
  const [r, g, b] = c.map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a: RGB, b: RGB): number {
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

/** Acerca `fg` a `target` lo justo para llegar a `min` sobre todos los fondos
 *  (los fondos pueden depender del propio color, como los distintivos teñidos). */
function ensure(fg: RGB, bgs: (c: RGB) => RGB[], target: RGB, min = 4.5): RGB {
  for (let t = 0; t <= 1.0001; t += 0.04) {
    const c = mix(fg, target, t);
    if (bgs(c).every((bg) => contrast(c, bg) >= min)) return c;
  }
  return target;
}

function guardContrast(mode: "dark" | "light") {
  const root = document.documentElement;
  const css = getComputedStyle(root);
  const get = (k: string) => parse(css.getPropertyValue(`--${k}`)) ?? ([128, 128, 128] as RGB);
  const set = (k: string, c: RGB) => root.style.setProperty(`--${k}`, hex(c));
  const far: RGB = mode === "dark" ? [255, 255, 255] : [0, 0, 0];

  // Dos capas: la página y sus tarjetas, y lo elevado (diálogos, avisos), que
  // en muchos esquemas es bastante más claro. Cada una tiene sus tonos de
  // texto (las capas elevadas los toman con la clase .elevated).
  const layers = {
    "": ["background", "surface", "surface-container-low", "surface-container"].map(get),
    "-hi": ["surface-container-high", "surface-container-highest"].map(get),
  };
  // Distintivos teñidos: el acento al 16 % sobre la superficie (app.css).
  const tint = (bgs: RGB[], c: RGB) => bgs.map((bg) => mix(bg, c, 0.16));

  set("on-surface", ensure(get("on-surface"), () => [...layers[""], ...layers["-hi"]], far));
  const variant = get("on-surface-variant");
  for (const [suffix, bgs] of Object.entries(layers)) {
    set(`on-surface-variant${suffix}`, ensure(variant, () => bgs, far));
    // El acento como relleno no se toca; solo su versión de texto.
    for (const k of ["primary", "secondary", "tertiary"]) {
      const c = get(k);
      set(`${k}-text${suffix}`, ensure(c, () => bgs, far));
      const tinted = tint(bgs, c);
      set(`${k}-badge${suffix}`, ensure(c, () => tinted, far));
    }
  }

  // Texto sobre relleno: se aleja del relleno hacia el extremo que más contrasta.
  const pairs: [string, string][] = [
    ["on-primary", "primary"],
    ["on-primary-container", "primary-container"],
    ["on-secondary-container", "secondary-container"],
    ["on-tertiary-container", "tertiary-container"],
    ["on-error-container", "error-container"],
  ];
  for (const [fg, bg] of pairs) {
    const b = get(bg);
    const ext: RGB = contrast([255, 255, 255], b) >= contrast([0, 0, 0], b) ? [255, 255, 255] : [0, 0, 0];
    set(fg, ensure(get(fg), () => [b], ext));
  }

  // El error también se escribe directamente sobre las superficies.
  set("error", ensure(get("error"), () => [...layers[""], ...layers["-hi"]], far));

  // Seleccionado: el acento mezclado con la superficie (ver app.css).
  const selected = mix(get("surface-container-high"), get("primary"), 0.24);
  set("selected", selected);
  set("on-selected", ensure(mix(get("on-surface"), get("primary"), 0.55), () => [selected], far));
}

/** Lo que dice el motor web; el backend sabe más (ver desktop_colors.rs). */
export const systemMode = (): "dark" | "light" => (media.matches ? "dark" : "light");

/** Aplica la paleta Material 3 (Caelestia o derivada) como variables CSS. */
export async function apply() {
  const root = document.documentElement;
  let mode = systemMode();
  try {
    const t = await api.theme(mode);
    root.removeAttribute("style");
    for (const [k, v] of Object.entries(t.colors)) {
      if (/^#[0-9a-f]{6}$/i.test(v)) root.style.setProperty(`--${kebab(k)}`, v);
    }
    mode = t.mode === "light" ? "light" : "dark";
    root.dataset.theme = mode;
    root.style.colorScheme = mode;
  } catch (e) {
    console.error("tema", e);
  }
  guardContrast(mode);
  store.themeTick++;
  // Para la pantalla de carga del próximo arranque (boot.js).
  try {
    const css = getComputedStyle(root);
    const colors: Record<string, string> = {};
    for (const k of ["background", "primary", "on-surface", "outline-variant"]) {
      colors[`--${k}`] = css.getPropertyValue(`--${k}`).trim();
    }
    localStorage.setItem("ls-boot", JSON.stringify({ mode, colors }));
  } catch {
    // Sin almacenamiento: la pantalla de carga usa los colores de reserva.
  }
}

export function initTheme(): Promise<void> {
  media.addEventListener("change", apply);
  on("theme-changed", apply);
  return apply();
}
