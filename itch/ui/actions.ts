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
