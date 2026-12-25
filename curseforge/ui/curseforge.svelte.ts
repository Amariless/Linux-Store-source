// Lo que comparte la interfaz de CurseForge: las llamadas al backend y el
// estado. Es lo único que se carga con la tienda apagada; los componentes se
// cargan al encenderla. No importa nada del estado general de la app.
import { invoke } from "@tauri-apps/api/core";
import { on, type GhBlock } from "../../src/lib/api";
import { t, tk } from "../../src/lib/i18n.svelte";

/** Qué ha fallado (curseforge/rust/problema.rs). */
export interface Problem {
  kind: "off" | "key" | "net" | "server" | "format" | "gone" | "page" | "cancelled" | "other";
  text: string;
  detail: string | null;
}
export const problem = (e: unknown): Problem => (e && typeof e === "object" && "kind" in e && "text" in e ? (e as Problem) : { kind: "other", text: String(e), detail: null });

export interface Status {
  key: boolean;
  key_page: string;
  terms_page: string;
  site: string;
  sorts: { id: number; name: string }[];
}
export interface Named {
  id: number;
  name: string;
}
export interface Project extends Named {
  game: number;
  class: number;
  text: string;
  author: string;
  authors: Named[];
  logo: string | null;
  /** El logotipo a su tamaño original. */
  logo_full: string | null;
  downloads: number;
  updated: string;
  url: string;
  /** El autor deja descargarlo desde otras apps. */
  open: boolean;
  shots: [string, string][];
  tags: string[];
}
export interface File extends Named {
  project: number;
  file: string;
  size: number;
  date: string;
  release: number;
  versions: string[];
  open: boolean;
  needs: number[];
}
export interface Page {
  project: Project;
  description: GhBlock[];
  files: File[];
  more: boolean;
  needs: Named[];
  folder: string | null;
  last: string | null;
  partial: Problem | null;
}
export interface Installed {
  game: number;
  class: number;
  project: number;
  file: number;
  path: string;
  size: number;
  state: "ok" | "changed" | "missing";
}
export interface Update {
  path: string;
  project: number;
  name: string;
  file: number;
  new: string;
  size: number;
  date: string;
}

export const cfApi = {
  status: () => invoke<Status>("cf_status"),
  setKey: (key: string) => invoke<void>("cf_set_key", { key }),
  forgetKey: () => invoke<void>("cf_forget_key"),
  heal: () => invoke<boolean>("cf_heal"),
  games: () => invoke<Named[]>("cf_games"),
  classes: (game: number) => invoke<Named[]>("cf_classes", { game }),
  search: (game: number, cls: number | null, query: string, author: number | null, sort: number, page: number) => invoke<{ items: Project[]; more: boolean; total: number }>("cf_search", { game, class: cls, query, author, sort, page }),
  page: (project: number) => invoke<Page>("cf_page", { project }),
  projects: (ids: number[]) => invoke<Project[]>("cf_projects", { ids }),
  files: (project: number, page: number) => invoke<{ files: File[]; more: boolean }>("cf_files", { project, page }),
  pickFolder: (start: string | null) => invoke<string | null>("cf_pick_folder", { start }),
  install: (project: number, file: number, name: string, folder: string) => invoke<number>("cf_install", { project, file, name, folder }),
  installed: () => invoke<Installed[]>("cf_installed"),
  folder: (path: string) => invoke<void>("cf_folder", { path }),
  remove: (path: string) => invoke<boolean>("cf_remove", { path }),
  updates: () => invoke<{ list: Update[]; names: Record<string, string> }>("cf_updates"),
  update: (u: Update) => invoke<number>("cf_update", { path: u.path, file: u.file, name: u.name }),
};

/** Dónde se está en la pestaña: lo que recorren atrás y adelante. */
export interface Place {
  game: number | null;
  cls: number | null;
  query: string;
  author: Named | null;
  sort: number;
  project: number | null;
}

const LAST = "curseforge-game";
const SORT = "curseforge-sort";

class CurseForge {
  status = $state.raw<Status | null>(null);
  games = $state.raw<Named[] | null>(null);
  installed = $state.raw<Installed[]>([]);
  updates = $state.raw<Update[]>([]);
  /** Nombre de cada proyecto, solo en memoria: no se pueden guardar. */
  names = $state.raw<Record<string, string>>({});
  /** Por qué no se ha podido mirar si hay actualizaciones. */
  note = $state.raw<Problem | null>(null);

  game = $state<number | null>(Number(localStorage.getItem(LAST)) || null);
  cls = $state<number | null>(null);
  /** Lo que se escribe, y lo que se ha buscado (al pulsar Intro). */
  input = $state("");
  query = $state("");
  /** Solo lo de este autor. */
  author = $state.raw<Named | null>(null);
  sort = $state(Number(localStorage.getItem(SORT)) || 0);
  project = $state<number | null>(null);

  // ---------- Diálogos ----------
  installing = $state.raw<{ page: Page; file: File } | null>(null);
  removing = $state.raw<Installed | null>(null);

  get place(): Place {
    return { game: this.game, cls: this.cls, query: this.query, author: this.author, sort: this.sort, project: this.project };
  }
  set place(p: Place) {
    this.game = p.game;
    this.cls = p.cls;
    if (p.query !== this.query) this.input = this.query = p.query;
    this.author = p.author;
    this.sort = p.sort;
    this.project = p.project;
  }
  pick(game: number) {
    if (game !== this.game) this.cls = null;
    this.game = game;
    this.project = this.author = null;
    this.input = this.query = "";
    localStorage.setItem(LAST, String(game));
  }
  /** Cómo se ordena, también la próxima vez. */
  order(sort: number) {
    this.sort = sort;
    localStorage.setItem(SORT, String(sort));
  }
  search(q: string) {
    this.input = this.query = q.trim();
    this.project = this.author = null;
  }
  /** Todo lo de un autor, en el juego que se está viendo. */
  by(a: Named) {
    this.search("");
    this.cls = null;
    this.author = a;
  }

  /** Se arregla solo, si hay un arreglo publicado. Una vez cada diez minutos. */
  #healing: { at: number; done: Promise<boolean> } | null = null;
  heal(): Promise<boolean> {
    if (!this.#healing || Date.now() - this.#healing.at > 600_000) this.#healing = { at: Date.now(), done: cfApi.heal().catch(() => false) };
    return this.#healing.done;
  }

  async loadStatus() {
    this.status = await cfApi.status();
  }
  /** Lo instalado: solo mira el disco. */
  async loadInstalled() {
    try {
      this.installed = await cfApi.installed();
      const have = new Set(this.installed.map((i) => i.path));
      this.updates = this.updates.filter((u) => have.has(u.path));
    } catch {
      /* Se queda lo que hubiera. */
    }
  }
  #checked = 0;
  /** Sin nada instalado no se pregunta. */
  async check(now = false) {
    if (!now && Date.now() - this.#checked < 6 * 3600_000) return;
    try {
      const r = await cfApi.updates();
      this.updates = r.list;
      this.names = r.names;
      this.note = null;
      this.#checked = Date.now();
    } catch (e) {
      this.note = problem(e);
    }
  }
  /** Al apagarla: no se queda nada en memoria. */
  clear() {
    this.status = null;
    this.games = null;
    this.updates = [];
    this.names = {};
    this.note = null;
    this.#checked = 0;
    this.project = this.cls = this.author = null;
    this.input = this.query = "";
  }
  init() {
    on<string>("installed-changed", (from) => {
      if (from === "curseforge") this.loadInstalled();
    });
  }
}
export const cf = new CurseForge();

const SORTS: Record<string, string> = { popular: tk("Populares"), downloads: tk("Más descargados"), updated: tk("Actualizados hace poco"), name: tk("Por nombre") };
// Lo que se añada en curseforge.json sin nombre aquí sale tal cual.
export const sortName = (n: string) => (SORTS[n] ? t(SORTS[n]) : n);
export const fileName = (path: string) => path.slice(path.lastIndexOf("/") + 1);
export const folderOf = (path: string) => (path.slice(0, path.lastIndexOf("/")) || "/").replace(/^\/home\/[^/]+/, "~");
