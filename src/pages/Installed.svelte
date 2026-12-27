<script lang="ts">
  import { untrack } from "svelte";
  import { slide } from "svelte/transition";
  import { t, tn } from "../lib/i18n.svelte";
  import { api, type InstalledApp, type LocalApp, type Orphan, type PcGame, type SourceKind } from "../lib/api";
  import { bytes, isFlatpak, SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import AppIcon from "../components/AppIcon.svelte";
  import Icon from "../components/Icon.svelte";
  import LocalRemoveDialog from "../components/LocalRemoveDialog.svelte";
  import Refresh from "../components/Refresh.svelte";
  import SourceFilter from "../components/SourceFilter.svelte";
  import Safe from "../components/Safe.svelte";
  import { cf } from "../../curseforge/ui/curseforge.svelte";
  import ItchGames from "../../itch/ui/Games.svelte";
  import ItchSafe from "../../itch/ui/Safe.svelte";
  import { itch } from "../../itch/ui/itch.svelte";

  /** Lo instalado de cada fuente, según va contestando. */
  let bySource = $state.raw<Partial<Record<SourceKind, InstalledApp[]>>>({});
  let errors = $state.raw<Partial<Record<SourceKind, string>>>({});
  const waiting = $derived(store.available.filter((k) => !bySource[k] && !errors[k]));
  const apps = $derived(
    store.env && waiting.length < store.available.length
      ? Object.values(bySource)
          .flat()
          // Primero las que tienen icono (apps de escritorio), luego por nombre.
          .sort((a, b) => Number(!!b.icon) - Number(!!a.icon) || a.name.localeCompare(b.name))
      : null,
  );
  let retry = $state(0);
  let local = $state<LocalApp[]>([]);
  /** Instalado con Steam o con Epic Games. */
  let pcGames = $state.raw<PcGame[]>([]);
  /** Restos de AppImages que ya no están. */
  let orphans = $state<Orphan[]>([]);
  /** AppImage (o restos) que se va a eliminar: diálogo abierto. */
  let removing = $state<{ desktop_id: string; name: string } | null>(null);
  let filter = $state("");
  let onlyApps = $state(true);
  let order = $state<"name" | "size">(localStorage.getItem("installed-order") === "size" ? "size" : "name");
  $effect(() => localStorage.setItem("installed-order", order));

  /** Pide todo otra vez. Cada fuente cambia la suya al llegar: la lista no se
   *  vacía mientras tanto. */
  function load(): Promise<unknown> {
    const all: Promise<unknown>[] = store.available.map((k) =>
      api.installed(k).then(
        (list) => {
          bySource = { ...bySource, [k]: list };
          if (errors[k]) errors = { ...errors, [k]: undefined };
        },
        (e) => (errors = { ...errors, [k]: String(e) }),
      ),
    );
    all.push(
      api.localApps().then((l) => (local = l), () => (local = [])),
      api.pcGames().then((l) => (pcGames = l), () => (pcGames = [])),
      cf.loadInstalled(),
      api.orphans().then((o) => (orphans = o), () => (orphans = [])),
    );
    return Promise.all(all);
  }
  $effect(() => {
    store.installedTick;
    store.catalogTick;
    retry;
    load();
  });
  const refresh = () => Promise.all([load(), itch.loadGames()]);

  // Para marcar las que tienen actualización (si ya se ha comprobado).
  const pending = $derived(new Set((store.updates?.updates ?? []).map((u) => `${u.source}:${u.id}`)));
  const match = (name: string, id: string) => !filter || name.toLowerCase().includes(filter.toLowerCase()) || id.toLowerCase().includes(filter.toLowerCase());

  const shown = $derived.by(() => {
    const v = (apps ?? []).filter(
      (a) => (store.sources.length === 0 || store.sources.includes(a.source)) && (!onlyApps || a.icon || isFlatpak(a.source)) && match(a.name, a.id),
    );
    return order === "size" ? v.sort((a, b) => (b.size ?? 0) - (a.size ?? 0)) : v;
  });
  // Tus apps no son de ninguna fuente: se ocultan si se filtra por una.
  const mine = $derived(store.sources.length ? [] : local.filter((a) => match(a.name, a.path)));

  const games = $derived(store.sources.length ? [] : itch.games.filter((g) => match(g.title, g.author)).sort((a, b) => (order === "size" ? b.size - a.size : a.title.localeCompare(b.title))));

  const pc = $derived(store.sources.length ? [] : pcGames.filter((g) => match(g.name, g.store)).sort((a, b) => (order === "size" ? b.size - a.size : 0)));

  const mods = $derived(store.sources.length ? [] : cf.installed.filter((i) => match(cf.names[i.project] ?? "", i.path)).sort((a, b) => (order === "size" ? b.size - a.size : 0)));

  async function openLocal(a: LocalApp) {
    try {
      await api.launchLocal(a.desktop_id);
      store.showToast(t("Abriendo {name}…", { name: a.name }));
    } catch (e) {
      store.showToast(String(e), "error");
    }
  }
  /** Se lo pide a su tienda, que tarda un poco en salir. */
  async function askGame(g: PcGame, uninstall = false) {
    try {
      await api.askPcGame(g, uninstall);
      store.showToast(uninstall ? t("Sigue en {store}: allí se elimina.", { store: g.store === "steam" ? "Steam" : "Epic Games" }) : t("Abriendo {name}…", { name: g.name }));
    } catch (e) {
      store.showToast(String(e), "error");
    }
  }
  const openFolder = (a: LocalApp) => api.openLocalFolder(a.desktop_id).catch((e) => store.showToast(String(e), "error"));
  /** Apartados plegados (se recuerda entre sesiones). */
  let folded = $state<Record<string, boolean>>(JSON.parse(localStorage.getItem("installed-folded") ?? '{"old":true}'));
  $effect(() => localStorage.setItem("installed-folded", JSON.stringify(folded)));
  const gone = $derived(orphans.filter((o) => match(o.name, o.missing)));
  let restoring = $state<string | null>(null);
  async function restore(o: Orphan) {
    restoring = o.desktop_id;
    try {
      await api.restoreOrphan(o.desktop_id);
      store.showToast(t("{name} vuelve a estar en su sitio.", { name: o.name }));
      store.installedTick++;
    } catch (e) {
      store.showToast(String(e), "error");
    } finally {
      restoring = null;
    }
  }
  const home = (p: string) => p.replace(/^\/home\/[^/]+/, "~");

  // Con muchos paquetes (sin «Solo apps») solo se montan las filas a las que se
  // ha llegado, y unas cuantas más; debajo queda su hueco, para que la barra de
  // desplazamiento mida lo mismo que con todas.
  const AHEAD = 1600;
  const GAP = 6;
  let page: HTMLElement;
  let list = $state<HTMLElement>();
  let limit = $state(40);
  let rowHeight = $state(68);
  let raf = 0;
  /** Filas que hacen falta para llenar lo que se ve. */
  function needed() {
    if (!list) return 40;
    if (list.children.length > 1) rowHeight = (list.children[1] as HTMLElement).offsetTop - (list.children[0] as HTMLElement).offsetTop || rowHeight;
    const below = page.getBoundingClientRect().bottom + AHEAD - list.getBoundingClientRect().top;
    return Math.max(40, Math.ceil(below / rowHeight));
  }
  function grow() {
    raf = 0;
    if (limit >= shown.length || limit >= needed()) return;
    limit += 20;
    raf = requestAnimationFrame(grow);
  }
  const more = () => {
    if (!raf && limit < shown.length) raf = requestAnimationFrame(grow);
  };
  /** El hueco avisa cuando se acerca: no se mide nada mientras se baja. */
  function near(el: HTMLElement) {
    const io = new IntersectionObserver((e) => e.at(-1)!.isIntersecting && more(), { root: page, rootMargin: `0px 0px ${AHEAD - 400}px 0px` });
    io.observe(el);
    return { destroy: () => io.disconnect() };
  }
  $effect(() => {
    shown;
    list;
    // Solo depende de la lista: al crecer no se vuelve a medir entera.
    untrack(() => {
      limit = Math.min(limit, needed());
      more();
    });
    return () => {
      cancelAnimationFrame(raf);
      raf = 0;
    };
  });
  const visible = $derived(shown.length > limit ? shown.slice(0, limit) : shown);
</script>

{#snippet fold(id: string, title: string, n: number)}
  <h2 class="fold-h">
    <button class="fold" aria-expanded={!folded[id]} onclick={() => (folded[id] = !folded[id])}>
      <span class="chev" class:rot={!folded[id]}><Icon name="chevron" size={18} /></span>{title}<span class="count">{n}</span>
    </button>
  </h2>
{/snippet}

{#if removing}
  <LocalRemoveDialog app={removing} onclose={() => (removing = null)} />
{/if}

<div class="page" bind:this={page}>
  <div class="head">
    <div>
      <div class="title"><h1 class="page-title">{t("Instaladas")}</h1><Refresh run={refresh} /></div>
      {#if apps}<p class="muted">{t("{shown} de {total} instaladas", { shown: shown.length, total: apps.length })}{local.length ? ` · ${tn(local.length, "{n} tuya", "{n} tuyas")}` : ""}</p>{/if}
    </div>
    <div class="filters">
      <SourceFilter all />
      <button class="chip" class:on={onlyApps} aria-pressed={onlyApps} onclick={() => (onlyApps = !onlyApps)}><Icon name="monitor" size={16} />{t("Solo apps")}</button>
      <div class="seg" role="group" aria-label={t("Ordenar")}>
        <button class:on={order === "name"} aria-pressed={order === "name"} onclick={() => (order = "name")}>{t("Nombre")}</button>
        <button class:on={order === "size"} aria-pressed={order === "size"} onclick={() => (order = "size")}>{t("Tamaño")}</button>
      </div>
      <button class="btn small tonal" title={t("AppImage, .flatpakref o paquete de tu distro (también puedes arrastrarlo a la ventana)")} onclick={() => store.pickFile()}>
        <Icon name="download" size={16} />{t("Instalar desde archivo")}
      </button>
      <label class="filter">
        <Icon name="search" size={16} />
        <input bind:value={filter} placeholder={t("Filtrar")} aria-label={t("Filtrar")} spellcheck="false" />
      </label>
    </div>
  </div>

  {#each store.available.filter((k) => errors[k]) as k (k)}
    <div class="failed" role="alert">
      <Icon name="warn" size={16} />
      <span>{t("No se pudo leer lo instalado con {source}: {error}", { source: SOURCE_SHORT[k], error: errors[k] ?? "" })}</span>
      <button class="btn small text" onclick={() => retry++}>{t("Reintentar")}</button>
    </div>
  {/each}
  {#if apps === null}
    <div class="list">
      {#each Array(8) as _}<div class="row card"><div class="skeleton" style="width:44px;height:44px;border-radius:12px"></div><div class="skeleton" style="height:14px;width:30%"></div></div>{/each}
    </div>
  {:else if shown.length === 0 && mine.length === 0 && games.length === 0 && pc.length === 0 && !waiting.length}
    <div class="empty"><Icon name="grid" /><p>{t("Nada que mostrar con estos filtros.")}</p></div>
  {:else}
    {#if mine.length}
      <section class="mine">
        {@render fold("mine", t("Tus apps"), mine.length)}
        {#if !folded.mine}
        <div class="fold-body" transition:slide={{ duration: 220 }}>
        <p class="muted small">{t("AppImages y programas de tu carpeta personal con su propio lanzador. Para añadir uno, arrástralo a la ventana o usa «Instalar desde archivo».")}</p>
        <div class="list">
          {#each mine as a, i (a.desktop_id)}
            <div class="row card" style="--i:{Math.min(i, 30)}">
              <div class="main static">
                <AppIcon src={a.icon} name={a.name} size={44} />
                <div class="meta">
                  <div class="name selectable">{a.name}</div>
                  <div class="muted small selectable" title={a.path}>{a.summary || home(a.path)}</div>
                </div>
              </div>
              <div class="info">
                {#if a.needs_fuse2}
                  <button class="fuse" title={t("Este AppImage no abre sin FUSE 2: instálalo")} onclick={() => store.installFuse2()}><Icon name="warn" size={14} />{t("Necesita FUSE 2")}</button>
                {/if}
                {#if store.ghUpdates.some((u) => u.desktop_id === a.desktop_id)}
                  <button class="upd" title={t("Hay una versión nueva: ver actualizaciones")} onclick={() => (store.tab = "updates")}><Icon name="download" size={14} />{t("Actualización")}</button>
                {/if}
                <span class="badge local">{a.kind === "appimage" ? "AppImage" : t("Programa")}</span>
                <span class="muted small size">{a.size ? bytes(a.size) : ""}</span>
              </div>
              <button class="btn small tonal" title={t("Abrir {name}", { name: a.name })} onclick={() => openLocal(a)}><Icon name="external" size={16} />{t("Abrir")}</button>
              <button class="icon-btn folder" title={t("Abrir la carpeta de {name}", { name: a.name })} aria-label={t("Abrir la carpeta de {name}", { name: a.name })} onclick={() => openFolder(a)}><Icon name="folder" size={18} /></button>
              {#if a.removable}
                <button class="icon-btn remove" title={t("Eliminar {name}", { name: a.name })} aria-label={t("Eliminar {name}", { name: a.name })} onclick={() => (removing = a)}><Icon name="trash" size={18} /></button>
              {:else}
                <span class="remove-gap"></span>
              {/if}
            </div>
          {/each}
        </div>
        </div>
        {/if}
      </section>
    {/if}
    {#if pc.length}
      <section class="mine">
        {@render fold("pc", t("Steam y Epic Games"), pc.length)}
        {#if !folded.pc}
        <div class="fold-body" transition:slide={{ duration: 220 }}>
        <p class="muted small">{t("Se abren, se actualizan y se desinstalan con su propia tienda.")}</p>
        <div class="list">
          {#each pc as g, i (g.store + g.id)}
            <div class="row card" style="--i:{Math.min(i, 30)}">
              <div class="main static">
                <AppIcon src={g.icon} name={g.name} size={44} />
                <div class="meta">
                  <div class="name selectable">{g.name}</div>
                  <div class="muted small selectable" title={g.folder}>{home(g.folder)}</div>
                </div>
              </div>
              <div class="info">
                <span class="badge local">{g.store === "steam" ? "Steam" : "Epic Games"}</span>
                <span class="muted small size">{g.size ? bytes(g.size) : ""}</span>
              </div>
              <button class="btn small tonal" title={t("Abrir {name}", { name: g.name })} onclick={() => askGame(g)}><Icon name="external" size={16} />{t("Abrir")}</button>
              <button class="icon-btn folder" title={t("Abrir la carpeta de {name}", { name: g.name })} aria-label={t("Abrir la carpeta de {name}", { name: g.name })} onclick={() => api.openPcGameFolder(g).catch((e) => store.showToast(String(e), "error"))}><Icon name="folder" size={18} /></button>
              <button class="icon-btn remove" title={t("Eliminar {name}", { name: g.name })} aria-label={t("Eliminar {name}", { name: g.name })} onclick={() => askGame(g, true)}><Icon name="trash" size={18} /></button>
            </div>
          {/each}
        </div>
        </div>
        {/if}
      </section>
    {/if}
    {#if games.length}
      <section class="mine">
        {@render fold("itch", t("Juegos de itch.io"), games.length)}
        {#if !folded.itch}<div transition:slide={{ duration: 220 }}><ItchSafe quiet><ItchGames {games} /></ItchSafe></div>{/if}
      </section>
    {/if}
    {#if mods.length}
      <section class="mine">
        {@render fold("curseforge", t("Archivos de CurseForge"), mods.length)}
        {#if !folded.curseforge}<div transition:slide={{ duration: 220 }}><Safe name="CurseForge" quiet load={() => import("../../curseforge/ui/Installed.svelte")} props={{ items: mods }} /></div>{/if}
      </section>
    {/if}
    {#if gone.length && !store.sources.length}
      <section class="mine">
        {@render fold("old", t("Lanzadores que no abren nada"), gone.length)}
        {#if !folded.old}
        <div class="fold-body" transition:slide={{ duration: 220 }}>
          <p class="muted small">{t("Su AppImage se borró, se movió o se cambió por otra versión, pero el lanzador sigue en el menú.")}</p>
          <div class="list">
            {#each gone as o (o.desktop_id)}
              <div class="row card">
                <div class="main static">
                  <AppIcon src={null} name={o.name} size={44} />
                  <div class="meta">
                    <div class="name selectable">{o.name}</div>
                    <div class="muted small selectable" title={o.missing}>
                      {#if o.other}{t("Es de una versión anterior: {name} sigue instalada.", { name: o.other })}
                      {:else if o.trashed}{t("Está en la papelera. Estaba en {path}", { path: home(o.missing) })}
                      {:else}{t("Ya no existe: {path}", { path: home(o.missing) })}{/if}
                    </div>
                  </div>
                </div>
                {#if o.trashed && !o.other}<button class="btn small tonal" disabled={!!restoring} onclick={() => restore(o)}><Icon name="back" size={16} />{t("Recuperar")}</button>{/if}
                <button class="btn small {o.trashed && !o.other ? 'text' : 'tonal'}" onclick={() => (removing = { desktop_id: o.desktop_id, name: o.name })}><Icon name="trash" size={16} />{t("Limpiar")}</button>
              </div>
            {/each}
          </div>
        </div>
        {/if}
      </section>
    {/if}
    {#if shown.length || waiting.length}
    {@render fold("store", t("De la tienda"), shown.length)}
    {#if !folded.store}
    <div class="list fold-body" bind:this={list} transition:slide={{ duration: 220 }}>
      {#each visible as a, i (a.source + a.id + a.scope)}
        {@const job = store.busy[`${a.source}:${a.id}`]}
        <div class="row card" class:still={i > 30} style="--i:{Math.min(i, 30)}">
          <button class="main" onclick={() => store.openDetail(a)}>
            <AppIcon src={a.icon} name={a.name} size={44} />
            <div class="meta">
              <div class="name">{a.name}</div>
              <div class="muted small">{a.summary || a.id}</div>
            </div>
          </button>
          <div class="info">
            {#if pending.has(`${a.source}:${a.id}`)}
              <button class="upd" title={t("Hay una versión nueva: ver actualizaciones")} onclick={() => (store.tab = "updates")}><Icon name="download" size={14} />{t("Actualización")}</button>
            {/if}
            {#if a.eol}
              <span class="eol" title={a.eol}><Icon name="warn" size={14} />{t("Sin mantenimiento")}</span>
            {/if}
            <span class="badge {a.source}">{SOURCE_SHORT[a.source]}{a.scope ? ` · ${a.scope === "user" ? t("usuario") : t("sistema")}` : ""}</span>
            <span class="muted small ver selectable">{a.version}</span>
            <span class="muted small size">{a.size ? bytes(a.size) : ""}</span>
          </div>
          {#if job}
            <div class="prog"><div style="transform:scaleX({job.progress ?? 0})"></div></div>
          {:else}
            {#if a.can_open}
              <button class="btn small tonal" title={t("Abrir {name}", { name: a.name })} onclick={() => store.launch(a)}><Icon name="external" size={16} />{t("Abrir")}</button>
              <button class="icon-btn folder" title={t("Abrir la carpeta de {name}", { name: a.name })} aria-label={t("Abrir la carpeta de {name}", { name: a.name })} onclick={() => store.openFolder(a)}><Icon name="folder" size={18} /></button>
            {/if}
            <button
              class="icon-btn remove"
              title={t("Desinstalar {name}", { name: a.name })}
              aria-label={t("Desinstalar {name}", { name: a.name })}
              onclick={() => (store.removeTarget = { source: a.source, id: a.id, name: a.name, scope: a.scope })}
            >
              <Icon name="trash" size={18} />
            </button>
          {/if}
        </div>
      {/each}
      {#if shown.length > limit}<div use:near style="height:{(shown.length - limit) * rowHeight - GAP}px"></div>{/if}
      {#if waiting.length}
        <div class="row card"><div class="skeleton" style="width:44px;height:44px;border-radius:12px"></div><div class="muted small" role="status">{t("Leyendo {sources}…", { sources: waiting.map((k) => SOURCE_SHORT[k]).join(", ") })}</div></div>
      {/if}
    </div>
    {/if}
    {/if}
  {/if}
</div>

<style>
  .failed {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 12px;
    padding: 6px 6px 6px 14px;
    border-radius: 12px;
    background: var(--error-container);
    color: var(--on-error-container);
    font-size: 13px;
  }
  .failed span {
    flex: 1;
    overflow-wrap: anywhere;
  }
  .failed .btn {
    color: inherit;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: end;
    gap: 16px;
    flex-wrap: wrap;
    margin-bottom: 18px;
  }
  .filters {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
    align-items: center;
  }
  .filter {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 10px;
    border-radius: 10px;
    border: 1px solid var(--outline-variant);
    color: var(--on-surface-variant);
  }
  .filter:focus-within {
    outline: 2px solid var(--primary);
  }
  .filter input {
    border: 0;
    background: none;
    outline: none;
    width: 120px;
    color: var(--on-surface);
  }
  .seg {
    display: flex;
    height: 32px;
    border: 1px solid var(--outline-variant);
    border-radius: 10px;
    overflow: hidden;
  }
  .seg button {
    padding: 0 12px;
    font-size: 13px;
    color: var(--on-surface-variant);
  }
  .seg button:focus-visible {
    outline-offset: -3px;
    border-radius: 9px;
  }
  .seg button + button {
    border-left: 1px solid var(--outline-variant);
  }
  .seg button.on {
    background: var(--selected);
    color: var(--on-selected);
    font-weight: 500;
  }
  .mine {
    margin-bottom: 22px;
  }
  .fold-h {
    margin: 0 0 8px;
    font-size: 16px;
    font-weight: 600;
  }
  .fold {
    display: flex;
    gap: 8px;
    align-items: center;
    width: 100%;
    padding: 8px 10px 8px 6px;
    margin-left: -6px;
    border-radius: 12px;
    font: inherit;
    color: var(--on-surface);
    text-align: left;
  }
  :global(html.pi) .fold:hover {
    background: color-mix(in srgb, var(--on-surface) 8%, transparent);
  }
  .count {
    padding: 1px 9px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 600;
    background: var(--surface-container-highest);
    color: var(--on-surface-variant-hi, var(--on-surface-variant));
  }
  .chev {
    display: inline-flex;
    color: var(--on-surface-variant);
    transition: transform var(--t-fast) var(--ease);
  }
  .chev.rot {
    transform: rotate(90deg);
  }
  .fold-body > .small {
    margin-bottom: 12px;
    white-space: normal;
  }
  .fuse,
  .eol {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 8px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    background: var(--error-container);
    color: var(--on-error-container);
  }
  .remove-gap {
    width: 34px;
    flex: none;
  }
  .badge.local {
    background: var(--surface-container-highest);
    color: var(--on-surface-variant-hi, var(--on-surface-variant));
  }
  .upd {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 8px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    background: var(--primary-container);
    color: var(--on-primary-container);
  }
  /* Discreto hasta que se apunta: no compite con «Abrir». */
  .folder,
  .remove {
    width: 34px;
    height: 34px;
    color: var(--on-surface-variant);
  }
  :global(html.pi) .remove:hover {
    background: var(--error-container);
    color: var(--on-error-container);
  }
  .list {
    display: grid;
    /* Sin el mínimo automático: un resumen largo ensanchaba la página. */
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 8px 14px 8px 8px;
    transition: background-color var(--t-fast) var(--ease);
    animation: in 360ms var(--ease-emph) backwards;
    animation-delay: calc(var(--i, 0) * 12ms);
  }
  /* Las que se montan al bajar no entran con animación: ya están ahí al llegar. */
  .row.still {
    animation: none;
    content-visibility: auto;
    /* Sin el relleno: 8 px arriba y abajo aparte. */
    contain-intrinsic-size: auto 52px;
  }
  @keyframes in {
    from {
      opacity: 0;
      transform: translateX(-8px);
    }
  }
  :global(html.pi) .row:hover {
    background: var(--card-hover);
  }
  .main {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: 1;
    min-width: 0;
    text-align: left;
    padding: 4px;
    border-radius: 12px;
  }
  .meta {
    min-width: 0;
  }
  .name {
    font-weight: 600;
  }
  .small {
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .info {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .ver {
    width: 130px;
    text-align: right;
  }
  .size {
    width: 64px;
    text-align: right;
  }
  .prog {
    width: 120px;
    height: 6px;
    border-radius: 3px;
    background: var(--surface-container-highest);
    overflow: hidden;
  }
  .prog div {
    height: 100%;
    background: var(--primary);
    transform-origin: left;
    transition: transform 300ms var(--ease);
  }
  /* Ventana estrecha: el nombre se tiene que leer (como en itch/ui/Games).
     En «De la tienda» no bajan los botones, que todas las filas tienen que
     medir lo mismo: se quita la versión, que está en la ficha. */
  @media (max-width: 900px) {
    .mine .row {
      flex-wrap: wrap;
      justify-content: end;
      row-gap: 4px;
    }
    .mine .main {
      flex-basis: 200px;
    }
    .mine .size,
    .ver {
      display: none;
    }
  }
</style>
