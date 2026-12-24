import { i18n, t, tk, tn } from "./i18n.svelte";
import type { SourceKind } from "./api";

export const CATEGORIES: { id: string; label: string; icon: string }[] = [
  { id: "AudioVideo", label: tk("Audio y vídeo"), icon: "music" },
  { id: "Development", label: tk("Desarrollo"), icon: "code" },
  { id: "Education", label: tk("Educación"), icon: "school" },
  { id: "Game", label: tk("Juegos"), icon: "game" },
  { id: "Graphics", label: tk("Gráficos"), icon: "brush" },
  { id: "Network", label: tk("Internet"), icon: "globe" },
  { id: "Office", label: tk("Oficina"), icon: "doc" },
  { id: "Science", label: tk("Ciencia"), icon: "flask" },
  { id: "System", label: tk("Sistema"), icon: "cpu" },
  { id: "Utility", label: tk("Utilidades"), icon: "tool" },
];

export function categoryLabel(id: string | null): string {
  const l = CATEGORIES.find((c) => c.id === id)?.label;
  return l ? t(l) : t("Sin categoría");
}

/** La distro primero, luego Flathub y luego snap. */
export const SOURCE_ORDER: Record<SourceKind, number> = { pacman: 0, apt: 0, dnf: 0, zypper: 0, flatpak: 1, elementary: 2, snap: 3 };

/** El gestor de paquetes de la propia distro. */
export const isNative = (s: SourceKind) => SOURCE_ORDER[s] === 0;

/** Sus apps las gestiona flatpak. */
export const isFlatpak = (s: SourceKind | "itch" | "curseforge") => s === "flatpak" || s === "elementary";

export const SOURCE_SHORT: Record<SourceKind | "itch" | "curseforge", string> = {
  pacman: "pacman",
  apt: "APT",
  dnf: "DNF",
  zypper: "zypper",
  flatpak: "Flathub",
  elementary: "elementary",
  snap: "Snap",
  itch: "itch.io",
  curseforge: "CurseForge",
};

export function bytes(n: number | null | undefined): string {
  if (n == null) return "—";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v < 10 && i > 0 ? 1 : 0)} ${u[i]}`;
}

/** «12 dic 2026», o nada si la fecha no se entiende. */
export function date(s: string | null | undefined): string {
  const d = new Date(s ?? "");
  return isNaN(+d) ? "" : new Intl.DateTimeFormat(i18n.locale, { dateStyle: "medium" }).format(d);
}

/** Tiempo que queda, redondeado: más precisión sería inventada. */
export function remaining(seconds: number): string {
  if (seconds < 45) return t("quedan unos segundos");
  const min = Math.max(1, Math.round(seconds / 60));
  if (min < 60) return tn(min, "queda {n} min aprox.", "quedan {n} min aprox.");
  return t("quedan {h} h {m} min aprox.", { h: Math.floor(min / 60), m: min % 60 });
}

/** Inicial para el avatar cuando no hay icono. */
export function initials(name: string): string {
  const w = name.replace(/[^\p{L}\p{N} ]/gu, " ").trim().split(/\s+/);
  return ((w[0]?.[0] ?? "?") + (w[1]?.[0] ?? "")).toUpperCase();
}
