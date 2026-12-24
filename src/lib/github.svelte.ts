// Lo que comparten la portada, las tarjetas y la ficha de GitHub.
import { api, type GhKind } from "./api";
import { i18n, tk } from "./i18n.svelte";

const colors = $state<{ map: Record<string, string> }>({ map: {} });
let asked = false;
/** Pide los colores de los lenguajes la primera vez que hacen falta. */
export function loadColors() {
  if (asked) return;
  asked = true;
  api.ghColors().then((c) => (colors.map = c), () => (asked = false));
}
/** Solo un color de verdad: va dentro de un estilo. */
export const langColor = (l: string) => (/^#[0-9a-f]{6}$/i.test(colors.map[l] ?? "") ? colors.map[l] : "var(--outline)");

const short = $derived(new Intl.NumberFormat(i18n.locale, { notation: "compact", maximumFractionDigits: 1 }));
export const compact = (n: number) => short.format(n);

export const KIND_SHORT: Partial<Record<GhKind, string>> = { appimage: "AppImage", deb: ".deb", rpm: ".rpm", pacman: "pacman", bundle: "Flatpak" };

export type GhOrder = "downloads" | "stars" | "rising" | "updated" | "new";
export const ORDERS: { id: GhOrder; label: string }[] = [
  { id: "downloads", label: tk("Más descargados") },
  { id: "stars", label: tk("Más estrellas") },
  { id: "rising", label: tk("En auge") },
  { id: "updated", label: tk("Recién actualizados") },
  { id: "new", label: tk("Más nuevos") },
];
/** Lista abierta en la pestaña GitHub. */
export interface GhList {
  category: string | null;
  order: GhOrder;
  signed: boolean;
  unsigned?: boolean;
  language: string | null;
  /** Solo AppImageHub. */
  hub?: boolean;
  state?: "" | "active" | "abandoned";
}
