import { mount } from "svelte";
import App from "./App.svelte";
import "./app.css";
import { on } from "./lib/api";
import { smoothWheel } from "./lib/scroll";
import { store } from "./lib/store.svelte";
import { initTheme } from "./lib/theme";
import { setLocale } from "./lib/i18n.svelte";
import { api } from "./lib/api";

// La ventana se muestra al instante (desde Rust) con la pantalla de carga de
// index.html; la app la quita cuando ya tiene contenido.
initTheme();
smoothWheel();

// Atrás y adelante: botones laterales del ratón y Alt + flechas.
for (const type of ["mousedown", "mouseup"] as const) {
  window.addEventListener(type, (e) => {
    if (e.button !== 3 && e.button !== 4) return;
    e.preventDefault();
    if (type === "mousedown") store.go(e.button === 3 ? -1 : 1);
  });
}
window.addEventListener("keydown", (e) => {
  if (!e.altKey || e.ctrlKey || e.shiftKey || e.metaKey || (e.key !== "ArrowLeft" && e.key !== "ArrowRight")) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  store.go(e.key === "ArrowLeft" ? -1 : 1);
}, true);

// Los :hover solo se aplican con la clase "pi" (ratón dentro). WebKitGTK a
// veces no avisa cuando el ratón sale rápido de la ventana; GTK sí
// ("pointer-left", desde Rust).
const root = document.documentElement;
// Mientras se hace scroll, sin efectos de hover: las tarjetas que pasan bajo
// el ratón no se animan ni repintan sombras, y el scroll va más fluido.
// Vuelven con el siguiente movimiento real del ratón.
let lastScroll = 0;
window.addEventListener(
  "scroll",
  () => {
    lastScroll = performance.now();
    if (root.classList.contains("pi")) root.classList.remove("pi");
  },
  { capture: true, passive: true },
);
window.addEventListener(
  "pointermove",
  () => {
    if (performance.now() - lastScroll < 150) return;
    if (!root.classList.contains("pi")) root.classList.add("pi");
  },
  { passive: true },
);
const leave = () => root.classList.remove("pi");
document.addEventListener("mouseleave", leave);
window.addEventListener("blur", leave);
on("pointer-left", leave);

// Ventana oculta o minimizada: nada se sigue animando.
document.addEventListener("visibilitychange", () => root.classList.toggle("away", document.hidden));

// Sin menú contextual del WebView (no es un navegador), salvo donde sirve para
// copiar o pegar: los campos y el texto seleccionado. Sin selección saldría el
// del navegador («Atrás», «Recargar»).
window.addEventListener("contextmenu", (e) => {
  const t = e.target as HTMLElement;
  const copy = getComputedStyle(t).webkitUserSelect === "text" && !!getSelection()?.toString();
  if (!copy && !t.closest("input, textarea")) e.preventDefault();
});

// El idioma antes de pintar nada: sin un instante en español. Si falla,
// la interfaz sale en español; si tarda, sale ya y cambia al llegar.
await Promise.race([
  api
    .env()
    .then((env) => setLocale(env.language))
    .catch(() => {}),
  new Promise((r) => setTimeout(r, 2000)),
]);

export default mount(App, { target: document.getElementById("app")! });
