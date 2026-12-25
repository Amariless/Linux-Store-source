// Lo que comparte la interfaz de itch.io: las llamadas al backend y el estado.
// No importa nada del estado general de la app: es la app la que lo usa a él.
import { invoke } from "@tauri-apps/api/core";
import { on, type GhBlock } from "../../src/lib/api";
import { t, tk } from "../../src/lib/i18n.svelte";

/** Qué ha fallado (itch/rust/problema.rs). */
export interface Problem {
  kind: "net" | "server" | "format" | "butler" | "login" | "game" | "cancelled" | "other";
  text: string;
  detail: string | null;
}
/** Cualquier error, como Problem: si no viene del backend, es de otra cosa. */
export const problem = (e: unknown): Problem => (e && typeof e === "object" && "kind" in e && "text" in e ? (e as Problem) : { kind: "other", text: String(e), detail: null });

export interface Status {
  butler: string | null;
  tested: string;
  supported: boolean;
  user: User | null;
  browser: boolean;
  purchases_page: string;
  keys_page: string;
  register_page: string;
  isolate: boolean;
  orders: string[];
  prices: string[];
  platforms: string[];
}
export interface User {
  id: number;
  name: string;
  username: string;
  url: string;
  cover: string | null;
  developer: boolean;
}
export interface Filter {
  tools: boolean;
  order: string;
  price: string;
  /** Lo más que se quiere pagar, en dólares. No lo filtra itch.io: se hace aquí. */
  max: number | null;
  /** Géneros y etiquetas: tiene que llevarlos todos. */
  tags: string[];
}
export interface Tag {
  slug: string;
  name: string;
}
export interface Item {
  url: string;
  title: string;
  author: string;
  text: string;
  cover: string | null;
  price: string | null;
  /** El precio en número, con su moneda («USD»; vacía si no se sabe). */
  amount: number;
  currency: string;
  /** Con rebaja: el precio de antes y el tanto por ciento. */
  full: string | null;
  off: number;
  updated: string | null;
  platforms: string[];
}
export interface List {
  items: Item[];
  more: boolean;
  stale: Problem | null;
}
export interface Page {
  id: number;
  url: string;
  title: string;
  author: string;
  author_url: string | null;
  cover: string | null;
  /** La portada a su tamaño original. */
  cover_full: string | null;
  price: string | null;
  full: string | null;
  off: number;
  /** Dónde se compra. */
  buy: string;
  /** Se juega en el navegador. */
  web: boolean;
  suggested: string | null;
  tags: string[];
  shots: [string, string][];
  description: GhBlock[];
  files: { name: string; size: string; linux: boolean; demo: boolean }[];
  rating: [number, number] | null;
  facts: [string, string][];
  partial: boolean;
  stale: Problem | null;
}
export interface Upload {
  id: number;
  name: string;
  file: string;
  size: number;
  demo: boolean;
  arch: string;
  date: string;
  version: string;
}
export interface Offer {
  uploads: Upload[];
  buy: boolean;
  free_space: number | null;
}
export interface Game {
  id: number;
  url: string;
  title: string;
  author: string;
  cover: string | null;
  folder: string;
  targets: { name: string; program: string; args: string[] }[];
  target: number;
  version: string;
  file: string;
  size: number;
  isolated: boolean;
  network: boolean;
  /** Vacío: se instaló desde la versión web y butler no lo conoce. */
  cave: string;
  running: boolean;
  /** Bytes de partidas y ajustes guardados. */
  data: number;
}
export interface Update {
  id: number;
  title: string;
  author: string;
  cover: string | null;
  current: string;
  new: string;
  size: number;
}

export const itchApi = {
  status: () => invoke<Status>("itch_status"),
  setup: (version: string | null) => invoke<void>("itch_setup", { version }),
  newer: () => invoke<string | null>("itch_newer"),
  reset: () => invoke<void>("itch_reset"),
  heal: (butler: boolean) => invoke<boolean>("itch_heal", { butler }),
  /** La página de itch.io, en una ventana de la app. */
  web: (url: string | null) => invoke<void>("itch_web", { url }),
  webSearch: (query: string) => invoke<void>("itch_web_search", { query }),
  loginBrowser: () => invoke<void>("itch_login_browser"),
  loginCancel: () => invoke<void>("itch_login_cancel"),
  loginKey: (key: string) => invoke<void>("itch_login_key", { key }),
  /** Vuelve a pedir el nombre y la foto. */
  me: () => invoke<void>("itch_me"),
  logout: () => invoke<void>("itch_logout"),
  list: (filter: Filter, platforms: string[], page: number) => invoke<List>("itch_list", { filter: { ...filter, platforms }, page }),
  tags: () => invoke<Tag[]>("itch_tags"),
  /** Lo que ya se conoce con ese nombre: no pregunta a itch.io. */
  search: (query: string) => invoke<Item[]>("itch_search", { query }),
  library: () => invoke<Item[]>("itch_library"),
  page: (url: string) => invoke<Page>("itch_page", { url }),
  /** ¿Es suyo este juego de pago? Hace falta haber entrado. */
  own: (game: number) => invoke<{ owned: boolean; demo: boolean }>("itch_own", { game }),
  offer: (game: number) => invoke<Offer>("itch_offer", { game }),
  install: (game: number, upload: number, name: string, cover: string | null) => invoke<number>("itch_install", { game, upload, name, cover }),
  installed: () => invoke<Game[]>("itch_installed"),
  play: (game: number) => invoke<void>("itch_play", { game }),
  options: (game: number, isolated: boolean, network: boolean, target: number) => invoke<void>("itch_options", { game, isolated, network, target }),
  folder: (game: number) => invoke<void>("itch_folder", { game }),
  remove: (game: number, data: boolean) => invoke<number>("itch_remove", { game, data }),
  updates: (now: boolean) => invoke<Update[]>("itch_updates", { now }),
  update: (game: number) => invoke<number>("itch_update", { game }),
};

export const NONE: Filter = { tools: false, order: "", price: "", max: null, tags: [] };
export const LINUX = ["linux"];

/** Los filtros se guardan para la próxima vez. */
const SAVED = "itch-filter";
function saved(): { platforms: string[]; filter: Filter | null } {
  try {
    const v = JSON.parse(localStorage.getItem(SAVED) ?? "{}");
    const list = (x: unknown) => (Array.isArray(x) ? x.filter((y) => typeof y === "string") : null);
    const text = (x: unknown) => (typeof x === "string" ? x : "");
    const f = v.filter && { tools: v.filter.tools === true, order: text(v.filter.order), price: text(v.filter.price), max: typeof v.filter.max === "number" ? v.filter.max : null, tags: list(v.filter.tags) ?? [] };
    return { platforms: list(v.platforms) ?? LINUX, filter: f && (f.price || f.max !== null || f.tags.length) ? f : null };
  } catch {
    return { platforms: LINUX, filter: null };
  }
}

/** ¿Pasa el filtro? Para lo que itch.io no filtra él mismo. Si no se sabe la
 *  plataforma, o el precio va en otra moneda, no se esconde. */
export const onPlatform = (i: Item, platforms: string[]) => !platforms.length || !i.platforms.length || i.platforms.some((p) => platforms.includes(p));
export const underMax = (i: Item, max: number | null) => max === null || !i.amount || (i.currency !== "" && i.currency !== "USD") || i.amount <= max;
const TOP: Record<string, number> = { "5-dollars-or-less": 5, "15-dollars-or-less": 15 };
export const atPrice = (i: Item, price: string) => (price === "free" ? !i.amount : price === "on-sale" ? i.off > 0 : TOP[price] ? i.amount > 0 && underMax(i, TOP[price]) : true);

/** Dónde se está en la pestaña: lo que recorren atrás y adelante. */
export interface Place {
  /** null = la portada. */
  filter: Filter | null;
  library: boolean;
  query: string;
  game: string | null;
}

class Itch {
  status = $state.raw<Status | null>(null);
  games = $state.raw<Game[]>([]);
  updates = $state.raw<Update[]>([]);
  /** Por qué no se ha podido mirar si hay actualizaciones. */
  note = $state.raw<Problem | null>(null);

  /** Qué plataformas se ven (ninguna: todas). Vale para toda la pestaña. */
  platforms = $state.raw<string[]>(saved().platforms);
  filter = $state.raw<Filter | null>(saved().filter);
  /** Todas las etiquetas, de más a menos usadas. */
  tags = $state.raw<Tag[]>([]);
  library = $state(false);
  /** Lo que se escribe, y lo que se ha buscado (al pulsar Intro). */
  input = $state("");
  query = $state("");
  /** Página del juego abierto. */
  game = $state<string | null>(null);

  // ---------- Diálogos ----------
  /** Entrar o instalar: con juego, sigue hasta instalarlo. */
  setup = $state.raw<{ page: Page | null } | null>(null);
  options = $state.raw<Game | null>(null);
  removing = $state.raw<Game | null>(null);

  get place(): Place {
    return { filter: this.filter, library: this.library, query: this.query, game: this.game };
  }
  set place(p: Place) {
    if (JSON.stringify(p.filter) !== JSON.stringify(this.filter)) this.filter = p.filter;
    this.#save();
    this.library = p.library;
    if (p.query !== this.query) this.input = this.query = p.query;
    this.game = p.game;
  }
  open(f: Partial<Filter> | null) {
    this.filter = f && { ...NONE, ...f };
    this.#save();
    this.library = false;
    this.input = this.query = "";
    this.game = null;
  }
  /** Cambia un filtro de lo que se está viendo. */
  set(x: Partial<Filter>) {
    this.filter = { ...(this.filter ?? NONE), ...x };
    this.#save();
  }
  setPlatforms(v: string[]) {
    this.platforms = v;
    this.#save();
  }
  clear() {
    this.platforms = LINUX;
    if (this.filter) this.filter = { ...NONE, tools: this.filter.tools, order: this.filter.order };
    this.#save();
  }
  #save() {
    localStorage.setItem(SAVED, JSON.stringify({ platforms: this.platforms, filter: this.filter }));
  }
  #tags: Promise<void> | null = null;
  loadTags(): Promise<void> {
    if (!this.#tags) {
      on<Tag[]>("itch-tags", (v) => (this.tags = v));
      this.#tags = itchApi.tags().then(
        (v) => void (this.tags = v),
        () => {},
      );
    }
    return this.#tags;
  }
  openLibrary() {
    this.open(null);
    this.library = true;
  }
  /** Busca. La dirección de un juego lo abre. */
  search(q: string) {
    q = q.trim();
    const m = q.match(/^(?:https?:\/\/)?([\w-]+\.itch\.io\/[\w-]+)/i);
    if (m && !/^www\./i.test(m[1])) {
      this.input = this.query;
      this.game = `https://${m[1]}`;
      return;
    }
    this.open(null);
    this.input = this.query = q;
  }

  /** Se arregla solo, si se puede. Una vez cada diez minutos: varios avisos a
   *  la vez comparten el intento. */
  #healing: { at: number; done: Promise<boolean> } | null = null;
  heal(butler: boolean): Promise<boolean> {
    if (!this.#healing || Date.now() - this.#healing.at > 600_000)
      this.#healing = {
        at: Date.now(),
        done: itchApi.heal(butler).then(async (ok) => {
          if (ok) await this.loadStatus();
          return ok;
        }).catch(() => false),
      };
    return this.#healing.done;
  }

  installed = (url: string) => this.games.find((g) => g.url === url);

  async loadStatus() {
    this.status = await itchApi.status();
  }
  async loadGames() {
    try {
      this.games = await itchApi.installed();
    } catch {
      /* Se queda lo que hubiera. */
    }
  }
  async check(now = false) {
    try {
      this.updates = await itchApi.updates(now);
      this.note = null;
    } catch (e) {
      this.note = problem(e);
    }
  }
  /** Al arrancar la app. No sale a internet ni pone en marcha butler. */
  init() {
    this.loadGames();
    on("installed-changed", () => this.loadGames());
  }
}
export const itch = new Itch();

const ORDERS: Record<string, string> = { "": tk("Populares"), "new-and-popular": tk("Nuevos y populares"), "top-rated": tk("Mejor valorados"), "top-sellers": tk("Más vendidos"), newest: tk("Más nuevos") };
const PRICES: Record<string, string> = { "": tk("Todo"), free: tk("Gratis"), "on-sale": tk("En oferta"), "5-dollars-or-less": tk("De pago, hasta 5 $"), "15-dollars-or-less": tk("De pago, hasta 15 $") };
const GENRES: Record<string, string> = {
  action: tk("Acción"),
  adventure: tk("Aventura"),
  "card-game": tk("Cartas"),
  educational: tk("Educativo"),
  fighting: tk("Lucha"),
  "interactive-fiction": tk("Ficción interactiva"),
  platformer: tk("De plataformas"),
  puzzle: tk("Puzles"),
  racing: tk("Carreras"),
  rhythm: tk("Ritmo"),
  rpg: tk("Rol"),
  shooter: tk("Disparos"),
  simulation: tk("Simulación"),
  sports: tk("Deportes"),
  strategy: tk("Estrategia"),
  survival: tk("Supervivencia"),
  "visual-novel": tk("Novela visual"),
  horror: tk("Terror"),
  singleplayer: tk("Un jugador"),
  multiplayer: tk("Multijugador"),
  "co-op": tk("Cooperativo"),
  fantasy: tk("Fantasía"),
  mystery: tk("Misterio"),
  space: tk("Espacio"),
  relaxing: tk("Relajante"),
  management: tk("Gestión"),
  "turn-based": tk("Por turnos"),
  "first-person": tk("Primera persona"),
  "open-world": tk("Mundo abierto"),
  exploration: tk("Exploración"),
};
const PLATFORMS: Record<string, string> = { linux: "Linux", windows: "Windows", mac: "macOS", android: "Android", web: tk("Web") };
/** Para comparar textos: sin mayúsculas ni tildes. */
export const plain = (s: string) => s.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").trim();
// Lo que se añada en itch.json sin nombre aquí sale tal cual.
const named = (m: Record<string, string>) => (id: string) => (m[id] ? t(m[id]) : id.replaceAll("-", " "));
export const orderName = named(ORDERS);
export const priceName = named(PRICES);
export const platformName = named(PLATFORMS);
/** El de aquí si lo tiene; si no, el de itch.io, que está en inglés. */
export const tagName = (id: string) => (GENRES[id] ? t(GENRES[id]) : (itch.tags.find((x) => x.slug === id)?.name ?? id.replaceAll("-", " ")));
