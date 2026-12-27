<script lang="ts">
  import { t } from "./lib/i18n.svelte";
  import { untrack } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { api } from "./lib/api";
  import { store, type Tab } from "./lib/store.svelte";
  import AppDetail from "./components/AppDetail.svelte";
  import AppImageDialog from "./components/AppImageDialog.svelte";
  import PackageFileDialog from "./components/PackageFileDialog.svelte";
  import Icon from "./components/Icon.svelte";
  import CloseDialog from "./components/CloseDialog.svelte";
  import AppUpdate from "./components/AppUpdate.svelte";
  import InstallDialog from "./components/InstallDialog.svelte";
  import JobsPanel from "./components/JobsPanel.svelte";
  import RepairDialog from "./components/RepairDialog.svelte";
  import ResetDialog from "./components/ResetDialog.svelte";
  import FlathubDialog from "./components/FlathubDialog.svelte";
  import Welcome from "./components/Welcome.svelte";
  import RemoveDialog from "./components/RemoveDialog.svelte";
  import SettingsDialog from "./components/SettingsDialog.svelte";
  import TitleBar from "./components/TitleBar.svelte";
  import DownloadDialog from "./components/DownloadDialog.svelte";
  import Itch from "../itch/ui/Itch.svelte";
  import ItchCheck from "./components/ItchCheck.svelte";
  import ItchDialogs from "../itch/ui/Dialogs.svelte";
  import ItchSafe from "../itch/ui/Safe.svelte";
  import Safe from "./components/Safe.svelte";
  import Github from "./pages/Github.svelte";
  import Explore from "./pages/Explore.svelte";
  import Installed from "./pages/Installed.svelte";
  import Updates from "./pages/Updates.svelte";
  import Wishlist from "./pages/Wishlist.svelte";

  const label = (x: Tab | "check") => (x === "check" ? t("Comprobar itch.io") : x === "explore" ? t("Explorar") : x === "installed" ? t("Instaladas") : x === "wishlist" ? t("Deseados") : t("Actualizaciones"));
  const order: Tab[] = ["explore", "github", "itch", "curseforge", "installed", "updates", "wishlist"];
  // Cada pestaña se monta la primera vez que se abre y después se queda viva
  // (oculta): volver a ella es instantáneo y conserva el scroll.
  /** El comprobador de itch.io está abierto. */
  let checking = $state(false);
  let visited = $state<Record<string, boolean>>({ explore: true });
  let prevTab: Tab = "explore";
  /** Pestaña anterior: se queda debajo mientras la nueva aparece encima. */
  let leaving = $state<Tab | null>(null);
  let leaveTimer: ReturnType<typeof setTimeout> | undefined;
  /** Explorar se queda montada: al volver a ella (o al quitar la pantalla de
   *  carga) sus secciones suben en cascada, como las demás pestañas la
   *  primera vez que se abren. */
  let entering = $state(false);
  let enterTimer: ReturnType<typeof setTimeout> | undefined;
  /** Al abrir la app, la pantalla de carga aún se está yendo: la cascada
   *  espera a que deje ver la portada. */
  let firstEnter = $state(false);
  function enterExplore(first = false) {
    firstEnter = first;
    entering = false;
    clearTimeout(enterTimer);
    requestAnimationFrame(() => {
      entering = true;
      enterTimer = setTimeout(() => (entering = false), 1100);
    });
  }
  /** Cada pestaña oculta deja de pintarse del todo (content-visibility): sus
   *  iconos no se quedan en pantalla. Se apunta dónde estaba el scroll por si
   *  el motor lo olvida al saltarse su contenido. */
  const viewEl: Partial<Record<Tab, HTMLElement>> = {};
  const scrolled: Partial<Record<Tab, number>> = {};
  const pageOf = (t: Tab) => viewEl[t]?.querySelector<HTMLElement>(".page");
  $effect.pre(() => {
    const t = store.tab;
    visited[t] = true;
    if (t !== prevTab) {
      scrolled[prevTab] = pageOf(prevTab)?.scrollTop ?? 0;
      requestAnimationFrame(() => {
        const p = pageOf(t);
        const y = scrolled[t];
        if (p && y !== undefined && p.scrollTop !== y) p.scrollTop = y;
      });
      leaving = prevTab;
      clearTimeout(leaveTimer);
      leaveTimer = setTimeout(() => (leaving = null), 170);
      if (t === "explore") enterExplore();
    }
    prevTab = t;
  });
  $effect(() => store.record(store.place));
  // Las demás pestañas se montan (ocultas) poco después de arrancar: así la
  // primera vez que se abren no se construyen durante la animación.
  $effect(() => {
    // En modo ligero, cuando se abran: cada una ocupa memoria.
    if (!store.booted || store.env?.light) return;
    // De una en una: juntas se notaba un parón.
    const left = order.filter((o) => o !== "curseforge" && store.hasTab(o));
    let timer = setTimeout(function next() {
      const o = left.find((x) => !untrack(() => visited[x]));
      if (!o) return;
      visited[o] = true;
      timer = setTimeout(next, 120);
    }, 900);
    return () => clearTimeout(timer);
  });

  // Pantalla de carga (index.html): se desvanece cuando la portada tiene
  // contenido o, como mucho, a los 6 s.
  function hideSplash() {
    const el = document.getElementById("splash");
    if (!el || el.classList.contains("out")) return;
    el.classList.add("out");
    setTimeout(() => el.remove(), 320);
  }
  $effect(() => {
    if (!store.booted) return;
    requestAnimationFrame(hideSplash);
    if (untrack(() => store.tab) === "explore") enterExplore(true);
  });
  // La bienvenida no espera al catálogo: ya tiene todo lo que enseña.
  $effect(() => {
    if (store.welcoming) requestAnimationFrame(hideSplash);
  });
  setTimeout(hideSplash, 6000);

  // Arrastrar un AppImage o un paquete a la ventana lo abre para instalarlo.
  const isAppImage = (p: string) => p.toLowerCase().endsWith(".appimage");
  const installable = (p: string) => isAppImage(p) || /\.(flatpakref|flatpak|rpm|deb|pkg\.tar(\.(zst|xz|gz))?)$/i.test(p);
  let dropping = $state<"ok" | "other" | null>(null);
  getCurrentWebview()
    .onDragDropEvent(({ payload }) => {
      if (payload.type === "enter") dropping = payload.paths.some(installable) ? "ok" : "other";
      else if (payload.type === "leave") dropping = null;
      else if (payload.type === "drop") {
        dropping = null;
        const p = payload.paths.find(installable);
        if (p) store.localFile = p;
        else if (payload.paths.length) store.showToast(t("Eso no es una app que se pueda instalar (AppImage, .flatpakref, .rpm o paquete de pacman)"), "error");
      }
    })
    .catch(() => {});

  /** El backend no contesta: se dice, en vez de dejar la interfaz esperando. */
  let broken = $state<string | null>(null);
  // Contador de actualizaciones, cuando el catálogo ya ha terminado de cargar:
  // las dos cosas a la vez ahogan a un equipo modesto.
  let counted = false;
  function count() {
    if (counted) return;
    counted = true;
    if (!store.updates) store.checkUpdates();
  }
  $effect(() => {
    if (!store.catalogLoading) setTimeout(count, 1000);
  });
  api.openedFile().then(
    (p) => p && installable(p) && (store.localFile = p),
    () => {},
  );
  store.init().catch((e) => {
    broken = String(e);
    hideSplash();
  }).then(() => {
    setTimeout(count, 45_000);
    // Y cada 3 horas si la app sigue abierta, sin pisar una tarea en marcha.
    setInterval(() => {
      const busy = Object.values(store.jobs).some((j) => j.state === "running" || j.state === "queued");
      if (!busy && Date.now() - store.updatesAt > 3 * 3600_000) store.checkUpdates();
    }, 10 * 60_000);
  });
</script>

<div class="shell" class:max={store.maximized}>
  <TitleBar />
  <main>
    {#each order as t (t)}
      {#if visited[t] && store.hasTab(t)}
        <div class="view" bind:this={viewEl[t]} class:active={store.tab === t} class:leaving={leaving === t && store.tab !== t} class:idle={store.tab !== t && leaving !== t} class:enter={t === "explore" && entering} class:first={firstEnter} inert={store.tab !== t || store.welcoming}>
          {#if t === "explore"}<Safe name={label(t)}><Explore /></Safe>
          {:else if t === "github"}<Safe name="GitHub"><Github /></Safe>
          {:else if t === "itch"}
            <ItchSafe><Itch /></ItchSafe>
            <!-- Fuera de lo que comprueba: si la pestaña se rompe, esto sigue. -->
            {#if store.env?.settings.itch_check}<button class="btn small filled check-itch" onclick={() => (checking = true)}><Icon name="shield" size={16} />{label("check")}</button>{/if}
          {:else if t === "curseforge"}<Safe name="CurseForge" load={() => import("../curseforge/ui/Curseforge.svelte")} />
          {:else if t === "installed"}<Safe name={label(t)}><Installed /></Safe>
          {:else if t === "wishlist"}<Safe name={label(t)}><Wishlist /></Safe>
          {:else}<Safe name={label(t)}><Updates /></Safe>{/if}
        </div>
      {/if}
    {/each}
    {#if store.detail}
      {#key store.detailKey}
        <AppDetail source={store.detail.source} id={store.detail.id} />
      {/key}
    {/if}
    {#if store.welcoming}<Welcome />{/if}
  </main>

  {#if store.installTarget}<InstallDialog app={store.installTarget} />{/if}
  {#if store.repairTarget}<RepairDialog target={store.repairTarget} />{/if}
  {#if store.resetTarget}<ResetDialog target={store.resetTarget} />{/if}
  {#if store.removeTarget}<RemoveDialog target={store.removeTarget} />{/if}
  <ItchSafe quiet><ItchDialogs /></ItchSafe>
  {#if checking}<ItchCheck onclose={() => (checking = false)} />{/if}
  {#if store.settingsOpen}<SettingsDialog />{/if}
  {#if store.flathubOpen}<FlathubDialog />{/if}
  {#if store.localFile}
    {#if isAppImage(store.localFile)}<AppImageDialog path={store.localFile} />{:else}<PackageFileDialog path={store.localFile} />{/if}
  {/if}
  {#if store.ghFile}{#key store.ghFile}<DownloadDialog url={store.ghFile} />{/key}{/if}
  {#if dropping}
    <div class="drop" class:other={dropping === "other"} transition:fade={{ duration: 140 }}>
      <div class="drop-box elevated">
        <Icon name={dropping === "ok" ? "download" : "warn"} size={32} />
        <p>{dropping === "ok" ? t("Suelta para instalarlo") : t("Eso no es una app que se pueda instalar")}</p>
      </div>
    </div>
  {/if}
  {#if store.closing}<CloseDialog />{/if}
  <JobsPanel />
  <AppUpdate />

  {#if broken}
    <div class="toast error" role="alert">{t("Linux Store no ha podido arrancar: {error}", { error: broken })}</div>
  {:else if store.toast}
    <div class="toast {store.toast.kind}" role={store.toast.kind === "error" ? "alert" : "status"} transition:fly={{ y: 20, duration: 260 }}>{store.toast.text}</div>
  {/if}
</div>

<style>
  .shell {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--background);
    /* Esquinas redondeadas y un borde muy leve para separar la ventana de
       cualquier fondo. Al maximizar, sin ninguno de los dos. */
    border-radius: 12px;
    border: 1px solid color-mix(in srgb, var(--outline-variant) 55%, transparent);
    overflow: hidden;
    /* Los elementos fixed (diálogos, avisos) quedan dentro del recorte. */
    contain: paint;
  }
  /* Modo compatible: ventana opaca, sin esquinas redondeadas. */
  :global(html.opaque) .shell,
  .shell.max {
    border-radius: 0;
    border: 0;
  }
  .drop {
    position: fixed;
    inset: var(--titlebar-h) 0 0 0;
    z-index: 40;
    display: grid;
    place-items: center;
    padding: 24px;
    background: color-mix(in srgb, var(--background) 75%, transparent);
    pointer-events: none;
  }
  .drop-box {
    display: grid;
    justify-items: center;
    gap: 12px;
    width: min(460px, 100%);
    padding: 40px 24px;
    border-radius: 28px;
    border: 2px dashed var(--primary);
    background: var(--surface-container-high);
    color: var(--primary-text);
    font-size: 16px;
    font-weight: 600;
    text-align: center;
  }
  .drop.other .drop-box {
    border-color: var(--outline);
    color: var(--on-surface-variant);
  }
  main {
    flex: 1;
    position: relative;
    overflow: hidden;
  }
  .view {
    position: absolute;
    inset: 0;
    visibility: hidden;
    /* Cada pestaña en su propia capa: sin esto, lo que lleva z-index dentro
       (los iconos) se pintaba encima de la pestaña nueva mientras la
       anterior terminaba de irse. */
    z-index: 0;
  }
  /* La pestaña nueva aparece sobre la anterior, que no se mueve ni se apaga:
     así no hay un instante vacío entre las dos. */
  .view.active {
    visibility: visible;
    z-index: 1;
    background: var(--background);
    animation: view-in 150ms var(--ease);
  }
  /* Abajo a la izquierda: las tareas van a la derecha. Por encima de la ficha de
     un juego. */
  .check-itch {
    position: absolute;
    left: 18px;
    bottom: 18px;
    z-index: 20;
    box-shadow: var(--shadow-lift);
  }
  .view.leaving {
    visibility: visible;
    pointer-events: none;
  }
  /* Oculta del todo: nada de su contenido se pinta ni se mantiene en capas. */
  .view.idle {
    content-visibility: hidden;
  }
  @keyframes view-in {
    from {
      opacity: 0;
    }
  }
  .view.enter.first {
    --lag: 160ms;
  }
  .view.enter :global(:is(.browse > .hero, .browse > .cats, .browse > .content, .browse .home > *)) {
    animation: section-in 460ms var(--ease-emph) backwards;
    animation-delay: var(--lag, 0ms);
  }
  .view.enter :global(.browse > .cats) {
    animation-delay: calc(var(--lag, 0ms) + 40ms);
  }
  .view.enter :global(.browse .home > :nth-child(1)),
  .view.enter :global(.browse > .content) {
    animation-delay: calc(var(--lag, 0ms) + 80ms);
  }
  .view.enter :global(.browse .home > :nth-child(2)) {
    animation-delay: calc(var(--lag, 0ms) + 130ms);
  }
  .view.enter :global(.browse .home > :nth-child(3)) {
    animation-delay: calc(var(--lag, 0ms) + 180ms);
  }
  .view.enter :global(.browse .home > :nth-child(n + 4)) {
    animation-delay: calc(var(--lag, 0ms) + 220ms);
  }
  @keyframes section-in {
    from {
      opacity: 0;
      transform: translateY(14px);
    }
  }
  .toast {
    position: fixed;
    left: 50%;
    bottom: 22px;
    transform: translateX(-50%);
    max-width: min(560px, 70vw);
    padding: 12px 18px;
    border-radius: 14px;
    background: var(--inverse-surface, var(--on-surface));
    color: var(--inverse-on-surface, var(--surface));
    font-size: 13px;
    z-index: 50;
    box-shadow: 0 10px 30px rgb(0 0 0 / 0.4);
    white-space: pre-line;
  }
  .toast.error {
    background: var(--error-container);
    color: var(--on-error-container);
  }
</style>
