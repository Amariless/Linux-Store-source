import { t } from "./i18n.svelte";
import { api, on, type AppEntry, type EnvInfo, type JobEvent, type Scope, type SortOrder, type SourceKind, type UpdatesReport } from "./api";

export type Tab = "explore" | "installed" | "updates";

export interface JobView extends JobEvent {
  log: string[];
  startedAt: number;
}

/** Un sitio de la app: lo que recorren atrás y adelante. */
interface Place {
  tab: Tab;
  detail: { source: SourceKind; id: string } | null;
  category: string | null;
  query: string;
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
  installTarget = $state<AppEntry | null>(null);
  removeTarget = $state<{ source: SourceKind; id: string; name: string; scope: Scope | null } | null>(null);
  settingsOpen = $state(false);
  /** Archivo que se está revisando para instalar (AppImage o paquete). */
  localFile = $state<string | null>(null);

  maximized = $state(false);
  jobs = $state<Record<number, JobView>>({});
  catalogTick = $state(0);
  /** Flathub ha publicado listas nuevas para la portada. */
  homeTick = $state(0);
  installedTick = $state(0);
  /** Último informe de actualizaciones (null = hay que volver a consultar). */
  updates = $state<UpdatesReport | null>(null);
  updatesLoading = $state(false);
  /** La última consulta falló (la cajita del contador se cierra). */
  updatesFailed = $state(false);
  get updatesCount(): number | null {
    return this.updates ? this.updates.updates.length : null;
  }

  /** Cuándo se comprobó por última vez (ms). */
  updatesAt = 0;

  async checkUpdates() {
    if (this.updatesLoading) return;
    this.updatesLoading = true;
    try {
      this.updates = await api.updates();
      this.updatesAt = Date.now();
      this.updatesFailed = false;
    } catch (e) {
      this.updatesFailed = true;
      this.showToast(String(e), "error");
    } finally {
      this.updatesLoading = false;
    }
  }
  toast = $state<{ text: string; kind: "ok" | "error" } | null>(null);
  #toastTimer: ReturnType<typeof setTimeout> | undefined;

  get busy(): Record<string, JobView> {
    const m: Record<string, JobView> = {};
    for (const j of Object.values(this.jobs)) {
      if ((j.state === "queued" || j.state === "running") && j.target) m[`${j.source}:${j.target}`] = j;
    }
    return m;
  }

  get catalogLoading(): boolean {
    return !!this.env?.sources.some((s) => s.available && s.status.state === "loading");
  }

  showToast(text: string, kind: "ok" | "error" = "ok") {
    this.toast = { text, kind };
    clearTimeout(this.#toastTimer);
    this.#toastTimer = setTimeout(() => (this.toast = null), kind === "error" ? 7000 : 3500);
  }

  /** Cambia al abrir otra app; no cambia al pasar a otro paquete de la misma
   *  (así la ficha no se vuelve a animar entera). */
  detailKey = $state(0);

  /** La portada ya tiene contenido: se quita la pantalla de carga. */
  booted = $state(false);

  // ---------- Atrás y adelante ----------
  #back: Place[] = [];
  #forward: Place[] = [];
  #here: Place = { tab: "explore", detail: null, category: null, query: "" };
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
    return { tab: this.tab, detail: this.detail ? { source: this.detail.source, id: this.detail.id } : null, category: this.category, query: this.query.trim() };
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
    this.tab = p.tab;
    this.category = p.category;
    this.query = p.query;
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
      if (status.state === "ready") this.catalogTick++;
    });
    on("catalog-done", () => {
      this.catalogTick++;
      this.#prefetched.clear();
    });
    on("home-changed", () => this.homeTick++);
    on("installed-changed", () => {
      this.installedTick++;
      // El backend vacía su caché de fichas: hay que volver a prepararlas.
      this.#prefetched.clear();
    });
    on<JobEvent>("job", (ev) => {
      const prev = this.jobs[ev.id];
      const log = prev?.log ?? [];
      if (ev.line) {
        // Puede traer varias líneas juntas (el backend las agrupa).
        log.push(...ev.line.split("\n"));
        if (log.length > 300) log.splice(0, log.length - 300);
      }
      this.jobs[ev.id] = { ...ev, log, startedAt: prev?.startedAt ?? Date.now(), progress: ev.progress ?? prev?.progress ?? null };
      if (ev.state === "done") {
        const msg = ev.kind === "install" ? t("{name}: instalado", { name: ev.name }) : ev.kind === "remove" ? t("{name}: desinstalado", { name: ev.name }) : t("{name}: actualizado", { name: ev.name });
        this.showToast(msg);
        if (ev.kind === "update") this.checkUpdates();
      } else if (ev.state === "failed") {
        this.showToast(`${ev.name}: ${ev.error ?? t("error")}`, "error");
      } else if (ev.state === "cancelled") {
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
      this.localFile = null;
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

  async cancelJob(id: number) {
    try {
      await api.cancelJob(id);
    } catch (err) {
      this.showToast(String(err), "error");
    }
  }

  dismissJob(id: number) {
    delete this.jobs[id];
  }
}

export const store = new Store();
