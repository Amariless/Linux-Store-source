import { setLocale, t } from "./i18n.svelte";
import { api, on, type Settings, type AppEntry, type EnvInfo, type GhUpdate, type JobEvent, type Scope, type SortOrder, type SourceKind, type StoreId, type UpdatesReport, type Wish } from "./api";

import { isFlatpak } from "./format";
import type { GhList } from "./github.svelte";
import { cf, type Place as CfPlace } from "../../curseforge/ui/curseforge.svelte";
import { itch, type Place as ItchPlace } from "../../itch/ui/itch.svelte";
import { wishlist } from "./wishlist.svelte";

export type SettingsTab = "general" | "stores" | "itch" | "privacy" | "about";
export type Tab = "explore" | "github" | "itch" | "curseforge" | "installed" | "updates" | "wishlist";

/** «by:Nombre» en el buscador: lo de esa persona (BY, en index.rs). */
export const BY = "by:";

export interface JobView extends JobEvent {
  startedAt: number;
}

/** Un sitio de la app: lo que recorren atrás y adelante. */
interface Place {
  tab: Tab;
  detail: { source: SourceKind; id: string } | null;
  category: string | null;
  query: string;
  /** Búsqueda y proyecto abiertos en la pestaña GitHub. */
  gh: string;
  list: GhList | null;
  repo: string | null;
  itch: ItchPlace;
  cf: CfPlace;
}

class Store {
  env = $state<EnvInfo | null>(null);
  tab = $state<Tab>("explore");
  query = $state("");
  /** Explorar: null = portada, "all" = todas, o el id de una categoría. */
  category = $state<string | null>(null);
  /** Orden de las listas de Explorar (lo cambia también «Ver todo»). */
  order = $state<SortOrder>("popular");
  /** Reseñas y valoraciones activadas en los ajustes. */
  get reviews(): boolean {
    return this.env?.settings.reviews !== false;
  }
  /** Fuentes activas en los filtros (vacío = todas). */
  sources = $state<SourceKind[]>([]);
  detail = $state<{ source: SourceKind; id: string } | null>(null);
  /** Pestaña GitHub: lo que se escribe, lo que se ha buscado (al pulsar
   *  Intro) y el proyecto abierto. */
  ghInput = $state("");
  ghQuery = $state("");
  repo = $state<string | null>(null);
  /** Lista abierta (categoría y filtros); null = la portada. */
  ghList = $state.raw<GhList | null>(null);
  /** Descarga de GitHub que se está revisando. */
  ghFile = $state<string | null>(null);

  /** Busca en GitHub. Una dirección o «dueño/nombre» abre ese proyecto. */
  /** Lo que ha hecho alguien, en todas las tiendas del catálogo. */
  searchBy(who: string) {
    this.tab = "explore";
    this.detail = null;
    this.query = BY + who;
  }
  async openJournal() {
    try {
      await api.openJournal();
    } catch (e) {
      this.showToast(String(e), "error");
    }
  }

  searchGithub(q: string) {
    q = q.trim();
    this.tab = "github";
    this.detail = null;
    const m = q.match(/^(?:https?:\/\/)?(?:www\.)?github\.com\/([\w.-]+\/[\w.-]+)/i) ?? q.match(/^([\w.-]+\/[\w.-]+)$/);
    this.repo = m ? m[1] : null;
    if (!m) this.ghInput = this.ghQuery = q;
  }
  closeRepo() {
    const last = this.#back[this.#back.length - 1];
    if (last && (last.tab === "wishlist" || (last.tab === "github" && !last.repo))) this.go(-1);
    else this.repo = null;
  }

  closeGame() {
    const last = this.#back[this.#back.length - 1];
    if (last && (last.tab === "wishlist" || (last.tab === "itch" && !last.itch.game))) this.go(-1);
    else itch.game = null;
  }

  closeMod() {
    const last = this.#back[this.#back.length - 1];
    if (last && (last.tab === "wishlist" || (last.tab === "curseforge" && !last.cf.project))) this.go(-1);
    else cf.project = null;
  }

  /** Abre algo de la lista de deseados en su tienda. */
  openWish(w: Wish) {
    if (w.store === "github") {
      this.repo = w.id;
      this.tab = "github";
    } else if (w.store === "itch") {
      itch.game = w.id;
      this.tab = "itch";
    } else if (w.store === "curseforge") {
      cf.project = Number(w.id);
      this.tab = "curseforge";
    } else this.openDetail({ source: w.store, id: w.id });
  }

  /** Abre una página en el navegador. */
  async openLink(url: string) {
    try {
      await api.openLink(url);
    } catch (e) {
      this.showToast(String(e), "error");
    }
  }
  installTarget = $state<AppEntry | null>(null);
  repairTarget = $state<{ source: SourceKind; id: string; name: string; scope: Scope | null } | null>(null);
  resetTarget = $state<{ source: SourceKind; id: string; name: string } | null>(null);
  removeTarget = $state<{ source: SourceKind; id: string; name: string; scope: Scope | null } | null>(null);
  settingsOpen = $state(false);
  /** Pestaña de Ajustes: se vuelve a la última. */
  settingsTab = $state<SettingsTab>("general");
  openSettings(tab: SettingsTab) {
    this.settingsTab = tab;
    this.settingsOpen = true;
  }
  /** Se ha pedido cerrar con algo en marcha: se pregunta. */
  closing = $state(false);
  /** Diálogo «Activar Flathub». */
  flathubOpen = $state(false);
  /** Flatpak se está instalando para después añadir Flathub. */
  #flathubAfter: SourceKind | null = null;

  /** Activa Flathub: primero flatpak, si falta, y después el repositorio. */
  async setupFlathub(native: SourceKind | null) {
    if (native) {
      await api.install(native, "flatpak", null);
      this.#flathubAfter = native;
    } else await this.#addFlathub();
  }
  async #addFlathub() {
    await api.flathubAdd();
    this.env = await api.env();
    this.showToast(t("Flathub está activado. Sus apps aparecen en un momento."));
    await api.refresh(false);
  }
  /** Archivo que se está revisando para instalar (AppImage o paquete). */
  localFile = $state<string | null>(null);

  maximized = $state(false);
  jobs = $state<Record<number, JobView>>({});
  catalogTick = $state(0);
  /** Ya hay apps que enseñar. */
  #content = false;
  /** Flathub ha publicado listas nuevas para la portada. */
  homeTick = $state(0);
  installedTick = $state(0);
  /** Último informe de actualizaciones (null = hay que volver a consultar). */
  updates = $state.raw<UpdatesReport | null>(null);
  /** Fuentes que aún están contestando. */
  updatesWaiting = $state<SourceKind[]>([]);
  get updatesLoading(): boolean {
    return this.updatesWaiting.length > 0;
  }
  /** La última consulta falló (la cajita del contador se cierra). */
  updatesFailed = $state(false);
  get updatesCount(): number | null {
    return this.updates ? this.updates.updates.length + this.ghUpdates.length + itch.updates.length + cf.updates.length : null;
  }

  /** Cuándo se comprobó por última vez (ms). */
  updatesAt = 0;

  /** Versiones nuevas de lo instalado desde GitHub. */
  ghUpdates = $state.raw<GhUpdate[]>([]);
  ghNotes = $state.raw<string[]>([]);
  /** `now`: lo ha pedido la persona, no vale lo guardado de hoy. */
  async checkGithub(now = false) {
    try {
      const r = await api.ghUpdates(now);
      this.ghUpdates = r.updates;
      this.ghNotes = r.notes;
    } catch (e) {
      this.ghNotes = [`GitHub: ${e}`];
    }
  }

  #reports: Partial<Record<SourceKind, UpdatesReport>> = {};

  /** ¿Se ha quitado esta tienda en Ajustes? */
  isHidden(s: StoreId): boolean {
    return !!this.env?.settings.hidden.includes(s);
  }
  /** CurseForge está activada (viene apagada). */
  get curseforge(): boolean {
    return !!this.env?.settings.curseforge;
  }
  async setCurseforge(on: boolean) {
    if (on === this.curseforge) return;
    if (!(await this.saveSettings({ curseforge: on }))) return;
    if (on) cf.check(true);
    else {
      if (this.tab === "curseforge") this.tab = "explore";
      cf.clear();
    }
  }
  /** Las pestañas que se enseñan. Las de tiendas apagadas ni se montan. */
  hasTab(t: Tab): boolean {
    return t === "curseforge" ? this.curseforge : !((t === "github" || t === "itch") && this.isHidden(t));
  }

  /** Quita o devuelve una tienda. Lo instalado desde ella no se toca. */
  async setHidden(s: StoreId, hide: boolean) {
    const hidden = (this.env?.settings.hidden ?? []).filter((x) => x !== s);
    if (!(await this.saveSettings({ hidden: hide ? [...hidden, s] : hidden }))) return;
    this.sources = this.sources.filter((x) => x !== s);
    if ((s === "github" && this.tab === "github") || (s === "itch" && this.tab === "itch")) this.tab = "explore";
    if (s === "appimagehub" && this.ghList?.hub) this.ghList = null;
    this.#prefetched.clear();
    this.catalogTick++;
  }

  /** Gestores que hay en este equipo. */
  get available(): SourceKind[] {
    return (this.env?.sources ?? []).filter((s) => s.available).map((s) => s.kind);
  }

  /** Pregunta a cada fuente por separado y enseña cada respuesta según
   *  llega: Flathub sin conexión no esconde lo que ya sabe APT. */
  async checkUpdates(only?: SourceKind, now = false) {
    if (!only) {
      this.checkGithub(now);
      // Las tiendas apagadas no usan internet.
      if (!this.isHidden("itch")) itch.check(now);
      if (this.curseforge) cf.check(now);
    }
    const kinds = (only ? [only] : this.available).filter((k) => !this.updatesWaiting.includes(k));
    if (!kinds.length) return;
    this.updatesWaiting = [...this.updatesWaiting, ...kinds];
    let failed = 0;
    await Promise.all(
      kinds.map(async (k) => {
        try {
          this.#reports[k] = await api.updates(k);
        } catch (e) {
          failed++;
          const label = this.env?.sources.find((s) => s.kind === k)?.label ?? k;
          this.#reports[k] = { updates: [], notes: [`${label}: ${e}`], all_only: [], download: {}, restart: false };
        }
        this.updatesWaiting = this.updatesWaiting.filter((w) => w !== k);
        this.#mergeReports();
      }),
    );
    this.updatesAt = Date.now();
    this.updatesFailed = failed === kinds.length && !this.updates?.updates.length;
  }
  #recheck(s: SourceKind | "itch" | "curseforge") {
    if (s === "itch") itch.check();
    else if (s === "curseforge") {
      if (this.curseforge) cf.check(true);
    }
    else this.checkUpdates(s);
  }
  #mergeReports() {
    const all = this.available.map((x) => this.#reports[x]).filter((r) => r !== undefined);
    this.updates = {
      updates: all.flatMap((r) => r.updates),
      notes: all.flatMap((r) => r.notes),
      all_only: all.flatMap((r) => r.all_only),
      download: Object.assign({}, ...all.map((r) => r.download)),
      restart: all.some((r) => r.restart),
    };
  }

  /** Paquetes recién actualizados: salen ya de la lista, sin esperar a que
   *  termine la tarea. Al terminar se vuelve a preguntar al gestor. */
  #applied(source: SourceKind, ids: string[]) {
    const r = this.#reports[source];
    const left = r?.updates.filter((u) => !ids.includes(u.id));
    if (!r || !left || left.length === r.updates.length) return;
    const gone = r.updates.reduce((n, u) => n + (ids.includes(u.id) ? (u.size ?? 0) : 0), 0);
    this.#reports[source] = { ...r, updates: left, download: { ...r.download, [source]: Math.max(0, (r.download[source] ?? 0) - gone) } };
    this.#mergeReports();
  }
  toast = $state<{ text: string; kind: "ok" | "error" } | null>(null);
  #toastTimer: ReturnType<typeof setTimeout> | undefined;

  /** Tareas en cola o en marcha, por paquete. */
  busy = $derived.by(() => {
    const m: Record<string, JobView> = {};
    for (const j of Object.values(this.jobs)) {
      if ((j.state === "queued" || j.state === "running") && j.target) m[`${j.source}:${j.target}`] = j;
    }
    return m;
  });

  /** «Actualizar todo» en cola o en marcha que alcanza a esa fuente. El de
   *  Flathub es `flatpak update`: también actualiza lo de elementary. */
  updatingAll(source: SourceKind): JobView | undefined {
    return Object.values(this.jobs).find((j) => j.kind === "update" && !j.target && (j.state === "queued" || j.state === "running") && (j.source === source || (j.source === "flatpak" && isFlatpak(source))));
  }

  /** Registro de cada tarea. Fuera del estado: son cientos de líneas que solo
   *  se ven si se abre el registro. */
  #logs = new Map<number, string[]>();
  #logTick = $state(0);
  log(id: number): string[] {
    this.#logTick;
    return this.#logs.get(id) ?? [];
  }

  /** Queda algo por cargar (una fuente que aún no ha empezado también cuenta). */
  get catalogLoading(): boolean {
    return !this.env || this.env.sources.some((s) => s.available && !this.isHidden(s.kind) && !["ready", "error"].includes(s.status.state));
  }

  /** Fuentes que no se han podido cargar o actualizar, con su motivo. */
  get catalogErrors(): { kind: SourceKind; label: string; error: string; count: number }[] {
    return (this.env?.sources ?? []).filter((s) => s.available && s.status.error && !this.isHidden(s.kind)).map((s) => ({ kind: s.kind, label: s.label, error: s.status.error!, count: s.status.count }));
  }

  /** Vuelve a cargar el catálogo. Si ya hay una carga en marcha, al terminar. */
  async reloadCatalog() {
    for (const s of this.env?.sources ?? []) if (s.available) s.status = { ...s.status, state: "loading", error: null };
    await api.refresh(true);
  }
  /** Lo mismo, y espera a que termine: las listas se ponen al día solas. */
  async refreshCatalog() {
    await this.reloadCatalog();
    for (const end = Date.now() + 300_000; this.catalogLoading && Date.now() < end; ) await new Promise((r) => setTimeout(r, 200));
  }

  showToast(text: string, kind: "ok" | "error" = "ok") {
    if (kind === "error") api.noteUi(text).catch(() => {});
    this.toast = { text, kind };
    clearTimeout(this.#toastTimer);
    this.#toastTimer = setTimeout(() => (this.toast = null), kind === "error" ? 7000 : 3500);
  }

  /** Cambia al abrir otra app; no cambia al pasar a otro paquete de la misma
   *  (así la ficha no se vuelve a animar entera). */
  detailKey = $state(0);

  /** Ha cambiado la paleta (las muestras de Ajustes se vuelven a pedir). */
  themeTick = $state(0);

  /** Primera vez: la bienvenida ocupa la ventana, bajo la barra de título. */
  get welcoming(): boolean {
    return !!this.env && !this.env.settings.welcomed;
  }

  /** Guarda ajustes y los aplica. Si no se puede, se dice y se vuelve a lo
   *  anterior (menos la bienvenida: se cierra aunque no se pueda apuntar). */
  async saveSettings(change: Partial<Settings>): Promise<boolean> {
    if (!this.env) return false;
    const before = $state.snapshot(this.env.settings);
    this.env.settings = { ...before, ...change };
    try {
      const r = await api.setSettings($state.snapshot(this.env.settings));
      this.env.language = r.language;
      this.env.light = r.light;
      document.documentElement.classList.toggle("lite", r.light);
      if (change.language !== undefined) await setLocale(r.language);
      return true;
    } catch (e) {
      if (!change.welcomed) this.env.settings = before;
      this.showToast(String(e), "error");
      return false;
    }
  }

  /** La portada ya tiene contenido: se quita la pantalla de carga. */
  booted = $state(false);

  // ---------- Atrás y adelante ----------
  #back: Place[] = [];
  #forward: Place[] = [];
  #here: Place = { tab: "explore", detail: null, category: null, query: "", gh: "", list: null, repo: null, itch: itch.place, cf: cf.place };
  #replace = false;
  /** Lo que hay abierto encima (diálogos, captura en grande): «atrás» lo
   *  cierra antes de cambiar de sitio. */
  #overlays: (() => void)[] = [];

  overlay(close: () => void): () => void {
    this.#overlays.push(close);
    return () => {
      this.#overlays = this.#overlays.filter((c) => c !== close);
    };
  }

  get place(): Place {
    return { tab: this.tab, detail: this.detail ? { source: this.detail.source, id: this.detail.id } : null, category: this.category, query: this.query.trim(), gh: this.ghQuery, list: this.ghList, repo: this.repo, itch: itch.place, cf: cf.place };
  }

  /** Se llama con cada cambio de sitio (App.svelte). */
  record(p: Place) {
    const typing = !!p.query && !!this.#here.query;
    const same = JSON.stringify(p) === JSON.stringify(this.#here);
    const replace = this.#replace || (typing && JSON.stringify({ ...p, query: "" }) === JSON.stringify({ ...this.#here, query: "" }));
    this.#replace = false;
    if (same) return;
    if (!replace) {
      this.#back.push(this.#here);
      if (this.#back.length > 50) this.#back.shift();
      this.#forward = [];
    }
    this.#here = p;
  }

  go(dir: -1 | 1) {
    if (dir === -1 && this.#overlays.length) return this.#overlays[this.#overlays.length - 1]();
    if (this.#overlays.length) return;
    const [from, to] = dir === -1 ? [this.#back, this.#forward] : [this.#forward, this.#back];
    const p = from.pop();
    if (!p) return;
    to.push(this.#here);
    this.#here = p;
    this.tab = this.hasTab(p.tab) ? p.tab : "explore";
    this.category = p.category;
    this.query = p.query;
    if (p.gh !== this.ghQuery) this.ghInput = this.ghQuery = p.gh;
    if (JSON.stringify(p.list) !== JSON.stringify(this.ghList)) this.ghList = p.list;
    this.repo = p.repo;
    itch.place = p.itch;
    cf.place = p.cf;
    if (JSON.stringify(p.detail) !== JSON.stringify(this.detail)) {
      if (p.detail) this.detailKey++;
      this.detail = p.detail;
    }
  }

  /** «Volver» de la ficha: lo mismo que atrás si se vino de una lista. */
  closeDetail() {
    const last = this.#back[this.#back.length - 1];
    if (last && !last.detail) this.go(-1);
    else this.detail = null;
  }

  openDetail(e: { source: SourceKind; id: string }, samePackageGroup = false) {
    // Cambiar de paquete en la misma ficha no es ir a otro sitio.
    if (samePackageGroup && this.detail) this.#replace = true;
    if (!samePackageGroup || !this.detail) this.detailKey++;
    this.detail = { source: e.source, id: e.id };
  }

  #prefetched = new Set<string>();
  /** Prepara la ficha (y sus capturas) antes de abrirla: al pasar el ratón. */
  prefetch(e: { source: SourceKind; id: string }) {
    const k = `${e.source}:${e.id}`;
    if (this.#prefetched.has(k)) return;
    this.#prefetched.add(k);
    api.prefetchDetail(e.source, e.id).catch(() => this.#prefetched.delete(k));
  }

  async init() {
    this.env = await api.env();
    on<{ source: SourceKind; status: EnvInfo["sources"][number]["status"] }>("catalog", ({ source, status }) => {
      if (!this.env) return;
      const s = this.env.sources.find((x) => x.kind === source);
      if (s) s.status = status;
      // Lo primero que llega se enseña ya; el resto, de una vez al terminar
      // (catalog-done), para no rehacer las listas a cada paso.
      if (!this.#content && status.count > 0) {
        this.#content = true;
        this.catalogTick++;
      }
    });
    this.#content = this.env.sources.some((s) => s.status.count > 0);
    on<boolean>("catalog-done", (changed) => {
      if (!changed) return;
      this.catalogTick++;
      this.#prefetched.clear();
    });
    // Lo que pasara entre la primera consulta y el aviso de arriba.
    this.env = await api.env();
    on("home-changed", () => this.homeTick++);
    $effect.root(() => {
      // Instalar o quitar un AppImage cambia lo que hay que avisar.
      let first = true;
      $effect(() => {
        this.installedTick;
        if (!first && this.updates) this.checkGithub();
        first = false;
      });
    });
    itch.init();
    cf.init();
    wishlist.init();
    on("installed-changed", () => {
      this.installedTick++;
      // El backend vacía su caché de fichas: hay que volver a prepararlas.
      this.#prefetched.clear();
    });
    on<null>("close-asked", () => (this.closing = true));
    on<JobEvent>("job", (ev) => {
      const prev = this.jobs[ev.id];
      if (ev.line) {
        // Puede traer varias líneas juntas (el backend las agrupa).
        const log = this.#logs.get(ev.id) ?? [];
        log.push(...ev.line.split("\n"));
        if (log.length > 300) log.splice(0, log.length - 300);
        this.#logs.set(ev.id, log);
        this.#logTick++;
      }
      this.jobs[ev.id] = { ...ev, line: null, startedAt: prev?.startedAt ?? Date.now(), progress: ev.progress ?? prev?.progress ?? null };
      if (ev.kind !== "remove" && ev.source !== "itch" && ev.source !== "curseforge" && ev.finished.length) this.#applied(ev.source, ev.finished);
      if (ev.state === "done") {
        const msg = ev.kind === "install" ? t("{name}: instalado", { name: ev.name }) : ev.kind === "remove" ? t("{name}: desinstalado", { name: ev.name }) : ev.kind === "repair" ? t("{name}: reparado", { name: ev.name }) : t("{name}: actualizado", { name: ev.name });
        this.showToast(msg);
        if (ev.kind === "update") {
          // Sale ya de la lista: hasta la respuesta del gestor se podría volver a pedir.
          if (ev.target && ev.source !== "itch" && ev.source !== "curseforge") this.#applied(ev.source, [ev.target]);
          this.#recheck(ev.source);
        }
        if (ev.kind === "install" && ev.target === "flatpak" && ev.source === this.#flathubAfter) {
          this.#flathubAfter = null;
          this.#addFlathub().catch((e) => this.showToast(String(e), "error"));
        }
      } else if (ev.state === "failed") {
        // Lo que se llegó a actualizar, y lo que no, según el gestor.
        if (ev.kind === "update") this.#recheck(ev.source);
        this.showToast(`${ev.name}: ${ev.error ?? t("error")}`, "error");
      } else if (ev.state === "cancelled") {
        if (ev.kind === "update" && ev.error) this.#recheck(ev.source);
        // Si estaba en marcha, el aviso explica qué ha quedado: más tiempo.
        setTimeout(() => this.dismissJob(ev.id), ev.error ? 9000 : 2500);
      }
    });
  }

  /** Abre el selector de archivos y revisa lo elegido. */
  async pickFile() {
    try {
      const p = await api.pickAppImage();
      if (p) this.localFile = p;
    } catch (e) {
      this.showToast(String(e), "error");
    }
  }

  /** Abre la ficha del paquete que trae FUSE 2 (para AppImages antiguos). */
  async installFuse2() {
    const p = await api.fuse2Package().catch(() => null);
    if (p) {
      this.localFile = this.ghFile = null;
      this.openDetail({ source: p[0], id: p[1] });
    } else this.showToast(t("Instala FUSE 2 (fuse2, libfuse2 o fuse-libs, según tu distro) con el gestor de paquetes."), "error");
  }

  async launch(e: { source: SourceKind; id: string; name?: string }) {
    try {
      await api.launch(e.source, e.id);
      this.showToast(t("Abriendo {name}…", { name: e.name ?? e.id }));
    } catch (err) {
      this.showToast(String(err), "error");
    }
  }

  /** Enseña el programa en su carpeta, en el gestor de archivos. */
  async openFolder(e: { source: SourceKind; id: string; scope?: Scope | null }) {
    try {
      await api.openAppFolder(e.source, e.id, e.scope ?? null);
    } catch (err) {
      this.showToast(String(err), "error");
    }
  }

  async cancelJob(id: number) {
    try {
      await api.cancelJob(id);
    } catch (err) {
      this.showToast(String(err), "error");
    }
  }

  dismissJob(id: number) {
    this.#logs.delete(id);
    delete this.jobs[id];
  }
}

export const store = new Store();
