// Envoltorio tipado del IPC con el backend. El frontend nunca construye
// comandos: solo manda fuente + id + ámbito.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type SourceKind = "pacman" | "apt" | "dnf" | "zypper" | "flatpak" | "elementary" | "snap";
/** Todo lo que se puede quitar en Ajustes: las fuentes y las demás tiendas. */
export type StoreId = SourceKind | "github" | "appimagehub" | "itch";
export type Scope = "system" | "user";

export interface AppEntry {
  source: SourceKind;
  id: string;
  name: string;
  summary: string;
  version: string;
  category: string | null;
  icon: string | null;
  repo: string | null;
  desktop: boolean;
  popularity: number;
  appstream_id: string | null;
  installed: boolean;
  /** La misma app en otras fuentes. */
  also: SourceKind[];
  /** Media de estrellas (1-5) de este paquete en ODRS y número de votos. */
  rating: number | null;
  rating_n: number;
}

export interface Shot {
  thumb: string;
  full: string;
  /** Tamaño de la miniatura (0 si no se conoce). */
  w: number;
  h: number;
  /** Qué es, si no es una captura. */
  label?: string;
  /** Una portada o un icono: no se agranda más allá de su tamaño. */
  cover?: boolean;
}

/** Un icono o una portada, para verlo en grande. */
export const coverShot = (label: string, thumb: string, full: string | null = null): Shot => ({ thumb, full: full ?? thumb, w: 0, h: 0, label, cover: true });

/** Algo de la lista de deseados (src-tauri/src/wishlist.rs). */
export interface Wish {
  store: WishStore;
  /** Id del paquete, dueño/nombre, dirección o número, según la tienda. */
  id: string;
  name: string;
  by: string;
  icon: string | null;
  price: string | null;
  added: number;
  checked: number;
  gone: boolean;
  /** La carpeta en la que está; vacío: en ninguna. */
  folder: string;
}
export type WishStore = SourceKind | "github" | "itch" | "curseforge";

export interface Rating {
  key: string;
  average: number;
  total: number;
  /** Votos de 1 a 5 estrellas. */
  stars: number[];
}

export interface Review {
  id: number;
  /** Escrita por ti desde Linux Store. */
  mine: boolean;
  summary: string;
  description: string;
  stars: number;
  user: string;
  distro: string;
  version: string;
  date: number;
}

export interface ReviewsReport {
  enabled: boolean;
  packages: { source: SourceKind; id: string; current: boolean; rating: Rating | null }[];
  reviews: Review[];
  error: string | null;
  can_review: boolean;
  installed_version: string | null;
  submit_id: string | null;
}

export interface AppDetail {
  entry: AppEntry;
  /** El icono a la mayor resolución que hay. */
  icon_big: string | null;
  source_label: string;
  description: string[];
  screenshots: Shot[];
  borrowed_from: string | null;
  /** Instalada y con lanzador: se puede abrir. */
  can_open: boolean;
  homepage: string | null;
  license: string | null;
  developer: string | null;
  download_size: number | null;
  installed_size: number | null;
  installed_version: string | null;
  /** Cuántas apps suyas hay en el catálogo, contando esta. */
  more_by: number;
  verified_developer: boolean;
  alternatives: AppEntry[];
  trust: Trust;
  /** Lo que propone pagar el autor (nunca es obligatorio). */
  payment: { price: number | null; url: string | null } | null;
  notes: string[];
}

/** Quién responde de lo que se instala. */
export interface Trust {
  level: "ok" | "warn" | "bad";
  title: string;
  text: string;
  keys: string[];
}

/** Secciones de la portada (listas de Flathub). */
export interface HomeLists {
  day: AppEntry | null;
  /** Captura de la app del día (url remota, para mediaUrl), si ya se conoce;
   *  si no, se pide con homeShot. */
  day_shot: string | null;
  week: AppEntry[];
  trending: AppEntry[];
  fresh: AppEntry[];
}

/** Versión nueva de la propia Linux Store. */
export interface AppUpdateInfo {
  current: string;
  version: string;
  notes: string;
}

export type SortOrder = "popular" | "rating" | "name";

export interface InstalledApp {
  source: SourceKind;
  id: string;
  name: string;
  version: string;
  size: number | null;
  scope: Scope | null;
  icon: string | null;
  summary: string;
  can_open: boolean;
  /** Por qué ha dejado de mantenerse (Flathub), si es el caso. */
  eol: string | null;
}

export interface UpdateInfo {
  source: SourceKind;
  id: string;
  name: string;
  current: string;
  new: string;
  scope: Scope | null;
  /** Es una app (con ficha), no un paquete del sistema. */
  app: boolean;
  icon: string | null;
  /** Descarga (si se sabe). */
  size: number | null;
}

export interface UpdatesReport {
  updates: UpdateInfo[];
  notes: string[];
  all_only: SourceKind[];
  /** Descarga total por fuente, con dependencias nuevas. */
  download: Partial<Record<SourceKind, number>>;
  /** Ya hay algo instalado que no se usa hasta reiniciar. */
  restart: boolean;
}

export interface InstallPlan {
  source: SourceKind;
  source_label: string;
  id: string;
  name: string;
  version: string;
  origin: string;
  origin_url: string | null;
  signing: { method: string; keys: string[]; detail: string | null };
  download_size: number | null;
  installed_size: number | null;
  packages: { name: string; version: string; size: number | null; repo: string | null }[];
  permissions: string[];
  warnings: string[];
  commands: string[][];
  needs_root: boolean;
  scope: Scope | null;
}

export interface CatalogStatus {
  state: "" | "idle" | "loading" | "ready" | "error";
  count: number;
  error: string | null;
}

export type Button = "menu" | "minimize" | "maximize" | "close";

export interface EnvInfo {
  version: string;
  distro: { id: string; name: string; family: string; version: string | null; desktop: string; immutable: boolean };
  sources: { kind: SourceKind; label: string; available: boolean; status: CatalogStatus }[];
  titlebar: { left: Button[]; right: Button[]; style: "kde" | "gnome" | "generic" };
  settings: Settings;
  /** Idioma en uso (el elegido o el del sistema). */
  language: string;
  /** El del sistema. */
  system_language: string;
  /** Idiomas con traducción, con su nombre en su propio idioma. */
  languages: { code: string; name: string }[];
  /** Modo ligero activo. */
  light: boolean;
  /** Si se pueden instalar apps de Flathub en este equipo. */
  flathub: "ready" | "no-remote" | "no-flatpak" | "blocked";
}

/** Lo que haría «Activar Flathub». */
export interface FlathubPlan {
  /** El paquete flatpak de la distro, si falta. */
  package: InstallPlan | null;
  url: string;
  key: string;
  command: string[];
}

export interface Settings {
  flatpak_scope: Scope;
  /** Valoraciones y reseñas de ODRS. */
  reviews: boolean;
  /** Idioma elegido; null = el del sistema. */
  language: string | null;
  /** Modo ligero: según el equipo, siempre o nunca. */
  performance: "auto" | "light" | "full";
  /** Según el escritorio, claro, oscuro o con los colores del escritorio. */
  theme: "auto" | "light" | "dark" | "system";
  /** Ya se ha visto la bienvenida. */
  welcomed: boolean;
  /** Tiendas que no se enseñan. */
  hidden: StoreId[];
  /** CurseForge, provisional: viene apagada. */
  curseforge: boolean;
  /** El comprobador de itch.io, apagado de fábrica. */
  itch_check: boolean;
}

export interface Theme {
  source: string;
  mode: "dark" | "light";
  scheme_name: string | null;
  colors: Record<string, string>;
}

export interface JobEvent {
  id: number;
  kind: "install" | "remove" | "update" | "repair";
  source: SourceKind | "itch" | "curseforge";
  target: string | null;
  name: string;
  state: "queued" | "running" | "done" | "failed" | "cancelled";
  progress: number | null;
  phase: string | null;
  /** Hasta «install» no se ha cambiado ningún programa. */
  stage: "prepare" | "download" | "install";
  /** Bytes por segundo, si se están descargando y ya se ha medido. */
  speed: number | null;
  /** Segundos que quedan de la etapa, si hay con qué calcularlos. */
  eta: number | null;
  /** Paquetes que se acaban de terminar. */
  finished: string[];
  line: string | null;
  error: string | null;
  /** Se puede cancelar ahora (en cola, o en marcha si la fuente sabe parar). */
  cancellable: boolean;
}

/** Una app tuya: un lanzador de tu carpeta que abre un programa de tu
 *  carpeta personal (AppImage, algo que compilaste…). */
export interface LocalApp {
  desktop_id: string;
  name: string;
  summary: string;
  icon: string | null;
  path: string;
  kind: "appimage" | "program";
  size: number | null;
  /** Necesita FUSE 2 para abrirse y no está instalado. */
  needs_fuse2: boolean;
  /** Se sabe qué archivos son suyos: se puede eliminar. */
  removable: boolean;
}

/** Algo instalado con Steam o con Epic Games. */
export interface PcGame {
  store: "steam" | "epic";
  id: string;
  name: string;
  size: number;
  icon: string | null;
  folder: string;
}

/** Lanzador que apunta a un AppImage que ya no existe. */
export interface Orphan {
  desktop_id: string;
  name: string;
  missing: string;
  /** Está en la papelera. */
  trashed: boolean;
  /** La misma app, que sí está, con otro lanzador. */
  other: string | null;
}

/** Paquete descargado (.flatpakref, .pkg.tar.zst, .rpm, .deb). */
export interface LocalPackage {
  path: string;
  file_name: string;
  kind: "flatpakref" | "pacman" | "rpm" | "deb" | "flatpak-bundle";
  source: SourceKind | null;
  id: string;
  name: string;
  version: string;
  summary: string;
  size: number;
  installed_size: number | null;
  origin: string | null;
  keys: string[];
  signing: string;
  flathub_id: string | null;
  problem: string | null;
}

/** Un AppImage revisado antes de instalarlo. */
export interface AppImageInfo {
  path: string;
  file_name: string;
  size: number;
  sha256: string;
  name: string;
  summary: string;
  version: string | null;
  icon: string | null;
  origin: string | null;
  signed: boolean;
  dest: string;
  /** [lanzador, ruta] de la versión que ya tienes. */
  replaces: [string, string] | null;
  installed_as: string | null;
  /** Necesita FUSE 2 y no está: [fuente, paquete] para instalarlo ("" si no se sabe). */
  fuse2: [string, string] | null;
}

export interface RemovalItem {
  path: string;
  kind: "program" | "folder" | "launcher" | "icon" | "config" | "cache" | "state" | "data";
  size: number;
  required: boolean;
  checked: boolean;
  note: string | null;
}
export interface RemovalPlan {
  name: string;
  items: RemovalItem[];
  running: boolean;
}

/** Qué haría «Reparar». `home`: la parte del programa que está en tu carpeta
 *  personal (Steam), con su tamaño. */
export interface RepairPlan {
  commands: string[][];
  needs_root: boolean;
  home: { dir: string; size: number; items: RemovalItem[] } | null;
  running: boolean;
}

export interface AppBackup {
  /** Fecha: «20261220-031500». */
  id: string;
  size: number;
  paths: string[];
}

export interface ResetPlan {
  items: RemovalItem[];
  running: boolean;
  /** Por qué no se ofrece. */
  blocked: string | null;
  backups: AppBackup[];
}

export interface VerifyReport {
  ok: boolean;
  problems: string[];
  notes: string[];
}

/** Pestaña GitHub. */
export interface GhRepo {
  full_name: string;
  name: string;
  owner: string;
  description: string;
  avatar: string | null;
  stars: number;
  license: string | null;
  language: string | null;
  created: string;
  pushed: string;
  archived: boolean;
  fork: boolean;
  homepage: string | null;
  url: string;
  forks: number;
  topics: string[];
  /** Icono de la app, si se conoce. */
  icon: string | null;
  downloads: number | null;
  languages: [string, number][];
  /** Formatos que se pueden instalar aquí (vacío: no se sabe). */
  kinds: GhKind[];
  released: string | null;
  signed: boolean;
  /** GitHub guarda un certificado de origen de sus archivos. */
  attested: boolean;
  hub: boolean;
  abandoned: boolean;
  flathub: string | null;
}
export interface GhPage {
  repos: GhRepo[];
  total: number;
  active: number;
  abandoned: number;
  languages: [string, number][];
  date: string;
}
export type GhSort = "" | "stars" | "updated" | "forks";
export interface GhFilter {
  category?: string | null;
  language?: string | null;
  signed?: boolean;
  unsigned?: boolean;
  hub?: boolean;
  state?: "" | "active" | "abandoned";
  order: string;
  offset?: number;
  limit: number;
}
export type GhKind = "appimage" | "deb" | "rpm" | "pacman" | "bundle" | "windows" | "mac" | "android" | "archive" | "side" | "other";
export interface GhAsset {
  name: string;
  url: string;
  size: number;
  updated: string;
  kind: GhKind;
  /** Por qué no se puede instalar aquí (null = sí se puede). */
  why: string | null;
  signed: boolean;
  downloads: number;
}
export interface GhRelease {
  tag: string;
  name: string;
  date: string;
  prerelease: boolean;
  url: string;
  assets: GhAsset[];
}
export interface GhLink {
  url: string;
  kind: "file" | "maybe" | "releases" | "flathub" | "web";
  id: string | null;
}
export interface GhSpan {
  text: string;
  bold?: boolean;
  code?: boolean;
  link?: GhLink;
  img?: string;
  width?: number;
}
export interface GhBlock {
  t: "h" | "p" | "li" | "quote" | "code" | "table" | "hr";
  level: number;
  center?: boolean;
  spans: GhSpan[];
  rows?: GhSpan[][][];
}
export interface GhSignal {
  level: "ok" | "info" | "warn";
  text: string;
  detail: string | null;
  flathub: string | null;
}
export interface GhProject {
  repo: GhRepo;
  releases: GhRelease[];
  releases_error: string | null;
  readme: GhBlock[];
  readme_error: string | null;
  signals: GhSignal[];
}
/** Versión nueva de un AppImage instalado desde GitHub. */
export interface GhUpdate {
  desktop_id: string;
  name: string;
  icon: string | null;
  repo: string;
  current: string;
  new: string;
  date: string;
  size: number;
  url: string;
}
/** Qué es un enlace, antes de bajarlo. */
export interface GhLook {
  url: string;
  repo: string;
  host: string;
  name: string;
  size: number | null;
  modified: string | null;
  page: boolean;
  kind: GhKind;
  why: string | null;
  release: boolean;
}
/** Lo descargado, revisado. */
export interface GhReport extends GhLook {
  sha256: string;
  matched: boolean;
  signature: string | null;
  attested: boolean;
  asked: boolean;
  root: boolean;
  appimage: AppImageInfo | null;
  package: LocalPackage | null;
  warnings: string[];
}

export const api = {
  wishes: () => invoke<Wish[]>("wishes"),
  wishAdd: (w: Pick<Wish, "store" | "id" | "name" | "by" | "icon" | "price">) => invoke<Wish[]>("wish_add", { wish: w }),
  wishRemove: (store: WishStore, id: string) => invoke<Wish[]>("wish_remove", { store, id }),
  wishCheck: () => invoke<void>("wish_check"),
  /** Abre la carpeta del registro de fallos. */
  openJournal: () => invoke<void>("open_journal"),
  noteUi: (text: string) => invoke<void>("note_ui", { text }),
  wishFolders: () => invoke<string[]>("wish_folders"),
  /** Crea (`from` vacío), cambia de nombre o borra (`to` vacío) una carpeta. */
  wishFolder: (from: string, to: string) => invoke<string[]>("wish_folder", { from, to }),
  wishMove: (store: WishStore, id: string, folder: string) => invoke<Wish[]>("wish_move", { store, id, folder }),
  env: () => invoke<EnvInfo>("get_env"),
  theme: (mode: string, choice: Settings["theme"] | null = null) => invoke<Theme>("get_theme", { mode, choice }),
  search: (query: string, sources: SourceKind[]) => invoke<AppEntry[]>("search", { query, sources }),
  /** Pregunta a las tiendas que no dan su catálogo entero. ¿Hay algo nuevo? */
  searchOnline: (query: string, sources: SourceKind[]) => invoke<boolean>("search_online", { query, sources }),
  browse: (category: string | null, sources: SourceKind[], offset = 0, limit = 48, order: SortOrder = "popular") =>
    invoke<AppEntry[]>("browse", { category, sources, offset, limit, order }),
  home: (sources: SourceKind[]) => invoke<HomeLists>("home", { sources }),
  /** Este AppImage de Linux Store, si aún no está en el menú. */
  openedFile: () => invoke<string | null>("opened_file"),
  ownAppImage: () => invoke<string | null>("own_appimage"),
  flathubPlan: () => invoke<FlathubPlan>("flathub_plan"),
  flathubAdd: () => invoke<void>("flathub_add"),
  repairPlan: (source: SourceKind, id: string, scope: Scope | null) => invoke<RepairPlan>("repair_plan", { source, id, scope }),
  repair: (source: SourceKind, id: string, scope: Scope | null, home: boolean) => invoke<number>("repair", { source, id, scope, home }),
  resetPlan: (source: SourceKind, id: string) => invoke<ResetPlan>("reset_plan", { source, id }),
  resetData: (source: SourceKind, id: string, paths: string[]) => invoke<AppBackup>("reset_data", { source, id, paths }),
  restoreBackup: (source: SourceKind, id: string, backup: string) => invoke<void>("restore_backup", { source, id, backup }),
  discardBackup: (source: SourceKind, id: string, backup: string) => invoke<void>("discard_backup", { source, id, backup }),
  homeShot: () => invoke<string | null>("home_shot"),
  appUpdateCheck: () => invoke<AppUpdateInfo | null>("app_update_check"),
  /** "restart", o el comando para terminar si la carpeta no es del usuario. */
  appUpdateInstall: () => invoke<"restart" | { command: string }>("app_update_install"),
  appRestart: () => invoke<void>("app_restart"),
  /** Esconde la ventana y cierra cuando acabe lo que está en marcha. */
  closeLater: () => invoke<void>("close_later"),
  launch: (source: SourceKind, id: string) => invoke<void>("launch_app", { source, id }),
  openAppFolder: (source: SourceKind, id: string, scope: Scope | null) => invoke<void>("open_app_folder", { source, id, scope }),
  canLaunch: (source: SourceKind, id: string) => invoke<boolean>("can_launch", { source, id }),
  localApps: () => invoke<LocalApp[]>("list_local_apps"),
  pcGames: () => invoke<PcGame[]>("list_pc_games"),
  askPcGame: (g: PcGame, uninstall = false) => invoke<void>("ask_pc_game", { store: g.store, id: g.id, uninstall }),
  openPcGameFolder: (g: PcGame) => invoke<void>("open_pc_game_folder", { store: g.store, id: g.id }),
  launchLocal: (desktopId: string) => invoke<void>("launch_local", { desktopId }),
  openLocalFolder: (desktopId: string) => invoke<void>("open_local_folder", { desktopId }),
  pickAppImage: () => invoke<string | null>("pick_appimage"),
  inspectAppImage: (path: string) => invoke<AppImageInfo>("inspect_appimage", { path }),
  installAppImage: (path: string, sha256: string, replace: boolean) => invoke<string>("install_appimage", { path, sha256, replace }),
  inspectPackage: (path: string) => invoke<LocalPackage>("inspect_package", { path }),
  installPackage: (path: string, scope: Scope | null) => invoke<number>("install_package", { path, scope }),
  ghBrowse: (filter: GhFilter) => invoke<GhPage>("gh_browse", { filter }),
  ghColors: () => invoke<Record<string, string>>("gh_colors"),
  ghSearch: (query: string, language: string | null, sort: GhSort, page: number, fresh = false) => invoke<{ repos: GhRepo[]; total: number; more: boolean }>("gh_search", { query, language, sort, page, fresh }),
  ghProject: (repo: string) => invoke<GhProject>("gh_project", { repo }),
  ghSafety: (repo: string, flathub: string[]) => invoke<GhSignal[]>("gh_safety", { repo, flathub }),
  ghLook: (url: string) => invoke<GhLook>("gh_look", { url }),
  ghDownload: (url: string) => invoke<GhReport>("gh_download", { url }),
  ghCancel: (url: string) => invoke<void>("gh_cancel", { url }),
  /** El lanzador creado, o null si el paquete queda como tarea. */
  ghInstall: (url: string, sha256: string, replace: boolean) => invoke<string | null>("gh_install", { url, sha256, replace }),
  ghUpdates: (now: boolean) => invoke<{ updates: GhUpdate[]; notes: string[] }>("gh_updates", { now }),
  ghSave: (url: string, sha256: string) => invoke<string>("gh_save", { url, sha256 }),
  ghDiscard: (url: string) => invoke<void>("gh_discard", { url }),
  openLink: (url: string) => invoke<void>("open_link", { url }),
  orphans: () => invoke<Orphan[]>("list_orphans"),
  restoreOrphan: (desktopId: string) => invoke<string>("restore_orphan", { desktopId }),
  fuse2Package: () => invoke<[SourceKind, string] | null>("fuse2_package_cmd"),
  localRemovalPlan: (desktopId: string) => invoke<RemovalPlan>("local_removal_plan", { desktopId }),
  localRemove: (desktopId: string, paths: string[]) =>
    invoke<{ trashed: number; freed: number; failed: string[] }>("local_remove", { desktopId, paths }),
  cancelJob: (id: number) => invoke<void>("cancel_job", { id }),
  detail: (source: SourceKind, id: string) => invoke<AppDetail>("app_detail", { source, id }),
  prefetchDetail: (source: SourceKind, id: string) => invoke<void>("prefetch_detail", { source, id }),
  reviews: (source: SourceKind, id: string) => invoke<ReviewsReport>("app_reviews", { source, id }),
  reviewSubmit: (source: SourceKind, id: string, stars: number, summary: string, description: string, userDisplay: string) =>
    invoke<number>("review_submit", { source, id, stars, summary, description, userDisplay }),
  reviewRemove: (reviewId: number) => invoke<void>("review_remove", { reviewId }),
  plan: (source: SourceKind, id: string, scope: Scope | null) => invoke<InstallPlan>("plan_install", { source, id, scope }),
  install: (source: SourceKind, id: string, scope: Scope | null) => invoke<number>("install", { source, id, scope }),
  remove: (source: SourceKind, id: string, scope: Scope | null) => invoke<number>("remove", { source, id, scope }),
  update: (source: SourceKind, id: string | null, scope: Scope | null) => invoke<number>("update", { source, id, scope }),
  installed: (source: SourceKind) => invoke<InstalledApp[]>("list_installed", { source }),
  updates: (source: SourceKind) => invoke<UpdatesReport>("list_updates", { source }),
  verify: () => invoke<Record<string, VerifyReport>>("verify_sources"),
  refresh: (force: boolean) => invoke<void>("refresh_catalog", { force }),
  /** Guarda los ajustes y devuelve lo que queda en uso. */
  setSettings: (settings: Settings) => invoke<{ language: string; light: boolean }>("set_settings", { settings }),
};

export function on<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}

/** base64url de un texto UTF-8. */
function b64url(s: string): string {
  const bytes = new TextEncoder().encode(s);
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** Toda imagen pasa por el protocolo media:// del backend (sin peticiones directas a terceros). */
export function mediaUrl(src: string | null | undefined): string | null {
  if (!src) return null;
  if (src.startsWith("https://")) return `media://localhost/u/${b64url(src)}`;
  if (src.startsWith("/")) return `media://localhost/f/${b64url(src)}`;
  return null;
}
