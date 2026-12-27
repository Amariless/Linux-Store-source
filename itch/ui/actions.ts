import { t } from "../../src/lib/i18n.svelte";
import { store } from "../../src/lib/store.svelte";
import { itch, itchApi, problem } from "./itch.svelte";

/** Abre un juego instalado. No necesita ni itch.io ni butler. */
export async function play(g: { id: number; title: string }) {
  store.showToast(t("Abriendo {name}…", { name: g.title }));
  try {
    await itchApi.play(g.id);
  } catch (e) {
    const p = problem(e);
    store.showToast(p.detail ? `${p.text}\n${p.detail}` : p.text, "error");
  }
  itch.loadGames();
}

/** Abre la carpeta de un juego en el gestor de archivos. */
export const openFolder = (g: { id: number }) => itchApi.folder(g.id).catch((e) => store.showToast(problem(e).text, "error"));

/** Avisa una vez, cuando el elemento está a punto de verse. */
const calls = new WeakMap<Element, () => void>();
const eye = new IntersectionObserver(
  (v) => {
    for (const x of v)
      if (x.isIntersecting) {
        eye.unobserve(x.target);
        calls.get(x.target)?.();
      }
  },
  { rootMargin: "120px" },
);
export function seen(node: Element, fn: () => void) {
  calls.set(node, fn);
  eye.observe(node);
  return { destroy: () => eye.unobserve(node) };
}
