<script lang="ts">
  import { t, tk, tn } from "../lib/i18n.svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import type { Button, EnvInfo } from "../lib/api";
  import { store, type Tab } from "../lib/store.svelte";
  import { cf } from "../../curseforge/ui/curseforge.svelte";
  import { itch } from "../../itch/ui/itch.svelte";
  import Icon from "./Icon.svelte";
  // Icono de la app: «package» de Twemoji (CC BY 4.0, ver CREDITS.md).
  import logo from "../assets/logo.svg";

  const win = getCurrentWindow();
  const maximized = $derived(store.maximized);
  let searchEl: HTMLInputElement | undefined = $state();

  $effect(() => {
    win.isMaximized().then((m) => (store.maximized = m));
    const un = win.onResized(async () => (store.maximized = await win.isMaximized()));
    return () => {
      un.then((f) => f());
    };
  });

  const fallback: EnvInfo["titlebar"] = { left: ["menu"], right: ["minimize", "maximize", "close"], style: "kde" };
  const layout = $derived(store.env?.titlebar ?? fallback);
  const ALL: { id: Tab; label: string; icon: string }[] = [
    { id: "explore", label: tk("Explorar"), icon: "compass" },
    { id: "github", label: "GitHub", icon: "branch" },
    { id: "itch", label: "itch.io", icon: "game" },
    { id: "curseforge", label: "CurseForge", icon: "box" },
    { id: "installed", label: tk("Instaladas"), icon: "grid" },
    { id: "updates", label: tk("Actualizaciones"), icon: "refresh" },
    { id: "wishlist", label: tk("Deseados"), icon: "heart" },
  ];
  const tabs = $derived(ALL.filter((x) => store.hasTab(x.id)));
  // Indicador deslizante medido sobre la pestaña activa (anchos variables).
  let tabEls: HTMLButtonElement[] = $state([]);
  let ind = $state({ x: 0, w: 0 });
  function measure() {
    const el = tabEls[tabs.findIndex((x) => x.id === store.tab)];
    if (el) ind = { x: el.offsetLeft, w: el.offsetWidth };
  }
  $effect(() => {
    store.tab;
    tabs;
    measure();
  });
  // Las pestañas cambian de ancho mientras se anima la cajita del contador:
  // el indicador las sigue.
  $effect(() => {
    const ro = new ResizeObserver(() => measure());
    for (const el of tabEls) if (el) ro.observe(el);
    return () => ro.disconnect();
  });

  // Cajita de actualizaciones: girando mientras se consulta, crece hasta el
  // ancho del número cuando llega, y se cierra si no hay ninguna.
  let numW = $state(0);
  const badge = $derived.by(() => {
    const n = store.updatesCount;
    if (n === null) return store.updatesFailed ? { mode: "closed", w: 0 } : { mode: "loading", w: 18 };
    if (n === 0) return { mode: "closed", w: 0 };
    return { mode: "number", w: Math.max(18, Math.ceil(numW) + 10) };
  });

  /** Arrastrar la ventana y doble clic para maximizar (como KWin). */
  function onDown(e: MouseEvent) {
    if (e.button !== 0) return;
    const t = e.target as HTMLElement;
    if (t.closest("button, input, a, .no-drag")) return;
    if (e.detail === 2) {
      win.toggleMaximize();
    } else {
      win.startDragging();
    }
  }

  function act(b: Button) {
    if (b === "minimize") win.minimize();
    else if (b === "maximize") win.toggleMaximize();
    else if (b === "close") win.close();
    else store.settingsOpen = !store.settingsOpen;
  }

  // En las pestañas GitHub e itch.io, el mismo campo busca allí, y solo al
  // pulsar Intro.
  const there = $derived(
    store.detail
      ? null
      : store.tab === "github"
        ? { get: () => store.ghInput, set: (v: string) => (store.ghInput = v), go: () => store.searchGithub(store.ghInput), undo: () => (store.ghInput = store.ghQuery), hint: t("Buscar en GitHub…") }
        : store.tab === "itch"
          ? { get: () => itch.input, set: (v: string) => (itch.input = v), go: () => itch.search(itch.input), undo: () => (itch.input = itch.query), hint: t("Buscar en itch.io…") }
          : store.tab === "curseforge"
            ? { get: () => cf.input, set: (v: string) => (cf.input = v), go: () => cf.search(cf.input), undo: () => (cf.input = cf.query), hint: t("Buscar en CurseForge…") }
            : null,
  );
  const text = $derived(there ? there.get() : store.query);

  // Buscar no es una pestaña: Explorar muestra los resultados mientras haya texto.
  function onSearchInput() {
    if (there) return;
    if (!store.query.trim()) return;
    store.tab = "explore";
    store.detail = null;
  }
  function onSearchKey(e: KeyboardEvent) {
    if (there && e.key === "Enter") there.go();
    if (e.key === "Escape") {
      if (there) there.undo();
      else store.query = "";
      searchEl?.blur();
    }
  }

  // Ctrl+F / "/" enfocan la búsqueda.
  function onKey(e: KeyboardEvent) {
    const typing = (e.target as HTMLElement)?.closest("input, textarea");
    if (store.welcoming) return;
    if ((e.ctrlKey && e.key.toLowerCase() === "f") || (!typing && e.key === "/")) {
      e.preventDefault();
      searchEl?.focus();
      searchEl?.select();
    }
  }
</script>

<svelte:window onkeydown={onKey} onresize={measure} />

{#snippet winButton(b: Button)}
  {#if b === "menu"}
    <button class="wb menu" title={t("Menú y ajustes")} aria-label={t("Menú y ajustes")} onclick={() => act(b)}>
      <img src={logo} width="22" height="22" alt="" draggable="false" />
    </button>
  {:else}
    {@const label = b === "minimize" ? t("Minimizar") : b === "maximize" ? (maximized ? t("Restaurar") : t("Maximizar")) : t("Cerrar")}
    <button class="wb {b}" title={label} aria-label={label} onclick={() => act(b)}>
      <svg viewBox="0 0 18 18" width="18" height="18" aria-hidden="true">
        {#if b === "minimize"}
          <path d="M5 7.5l4 4 4-4" />
        {:else if b === "maximize"}
          {#if maximized}<path d="M5 9l4-4 4 4-4 4z" />{:else}<path d="M5 10.5l4-4 4 4" />{/if}
        {:else}
          <path d="M5.5 5.5l7 7M12.5 5.5l-7 7" />
        {/if}
      </svg>
    </button>
  {/if}
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<header class="titlebar style-{layout.style}" class:many={tabs.length > 6} onmousedown={onDown}>
  <div class="side left">
    {#each layout.left as b}{@render winButton(b)}{/each}
  </div>

  <div class="brand">Linux Store</div>

  <!-- En la bienvenida solo quedan los botones de la ventana (y arrastrarla). -->
  <nav class="tabs" class:off={store.welcoming} inert={store.welcoming}>
    <div class="indicator" style="transform:translateX({ind.x}px);width:{ind.w}px"></div>
    {#each tabs as tab, i}
      <button
        bind:this={tabEls[i]}
        class="tab"
        class:on={store.tab === tab.id}
        title={t(tab.label)}
        aria-label={tab.id === "updates" && store.updatesCount ? `${t(tab.label)}: ${store.updatesCount}` : t(tab.label)}
        aria-current={store.tab === tab.id && !store.detail ? "page" : undefined}
        onclick={() => {
          // Pulsar GitHub estando en un proyecto vuelve a la lista.
          if (tab.id === "github" && store.tab === "github" && !store.detail) store.repo = null;
          if (tab.id === "itch" && store.tab === "itch" && !store.detail) itch.game = null;
          if (tab.id === "curseforge" && store.tab === "curseforge" && !store.detail) cf.project = null;
          store.tab = tab.id;
          store.detail = null;
        }}
      >
        <Icon name={tab.icon} size={17} />
        {#if tab.id !== "wishlist"}<span>{t(tab.label)}</span>{/if}
        {#if tab.id === "updates"}
          <span
            class="count {badge.mode}"
            style="width:{badge.w}px"
            title={badge.mode === "loading" ? t("Buscando actualizaciones…") : undefined}
            aria-label={badge.mode === "number" ? tn(store.updatesCount ?? 0, "{n} actualización", "{n} actualizaciones") : undefined}
          >
            <span class="spinner" aria-hidden="true"></span>
            {#if store.updatesCount}
              {#key store.updatesCount}<span class="num" bind:offsetWidth={numW}>{store.updatesCount}</span>{/key}
            {/if}
          </span>
        {/if}
      </button>
    {/each}
  </nav>

  <label class="search no-drag" class:off={store.welcoming} inert={store.welcoming} class:active={!!text.trim()}>
    <Icon name="search" size={17} />
    <input bind:this={searchEl} bind:value={() => text, (v) => (there ? there.set(v) : (store.query = v))} oninput={onSearchInput} onfocus={onSearchInput} onkeydown={onSearchKey} placeholder={there?.hint ?? t("Buscar apps…")} aria-label={there?.hint ?? t("Buscar apps")} spellcheck="false" />
  </label>

  <div class="side right">
    {#each layout.right as b}{@render winButton(b)}{/each}
  </div>
</header>

<style>
  .titlebar {
    height: var(--titlebar-h);
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0 8px;
    background: var(--surface-container-lowest);
    border-bottom: 1px solid color-mix(in srgb, var(--outline-variant) 50%, transparent);
    position: relative;
    z-index: 20;
  }
  .side {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: none;
  }
  .brand {
    font-weight: 600;
    font-size: 14px;
    color: var(--on-surface-variant);
    white-space: nowrap;
    padding-left: 4px;
  }
  .side.left:empty + .brand {
    padding-left: 10px;
  }

  /* Pestañas con indicador deslizante */
  .tabs {
    position: relative;
    display: flex;
    margin: 0 auto;
    /* Si no caben, se acortan ellas: los botones de la ventana no se salen. */
    min-width: 0;
    height: 36px;
    padding: 3px;
    border-radius: 999px;
    background: var(--surface-container);
  }
  .off {
    visibility: hidden;
  }
  .indicator {
    position: absolute;
    top: 3px;
    bottom: 3px;
    left: 0;
    border-radius: 999px;
    background: var(--selected);
    transition:
      transform 240ms var(--ease),
      width 240ms var(--ease-emph);
  }
  .tab {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    padding: 0 14px;
    border-radius: 999px;
    font-size: 13px;
    font-weight: 500;
    color: var(--on-surface-variant);
    transition: color var(--t-med) var(--ease);
    min-width: 0;
  }
  .tab > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  :global(html.pi) .tab:hover {
    color: var(--on-surface);
  }
  .tab.on {
    color: var(--on-selected);
  }
  .count {
    position: relative;
    flex: none;
    height: 18px;
    border-radius: 9px;
    background: var(--primary);
    color: var(--on-primary);
    font-size: 11px;
    font-weight: 700;
    overflow: hidden;
    transition:
      width 420ms var(--ease-emph),
      margin 420ms var(--ease-emph),
      opacity 260ms var(--ease),
      background-color 260ms var(--ease),
      transform 420ms var(--ease-emph);
    animation: pop 380ms var(--ease-emph);
  }
  @keyframes pop {
    from {
      transform: scale(0);
    }
  }
  /* Consultando: la cajita es un aro que gira. */
  .count.loading {
    background: color-mix(in srgb, var(--primary) 22%, transparent);
  }
  .spinner {
    position: absolute;
    inset: 3px;
    border-radius: 50%;
    border: 2px solid var(--primary);
    border-right-color: transparent;
    animation: spin 0.8s linear infinite;
    opacity: 0;
    transition: opacity 200ms var(--ease);
  }
  .count.loading .spinner {
    opacity: 1;
  }
  /* Oculto no gira: si no, WebKit seguiría animándolo para nada. */
  .count:not(.loading) .spinner {
    animation-play-state: paused;
  }
  .num {
    position: absolute;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    line-height: 1;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
    animation: num-in 360ms var(--ease-emph) both;
  }
  @keyframes num-in {
    from {
      opacity: 0;
      transform: translate(-50%, 30%);
    }
  }
  /* Sin actualizaciones: se cierra (y el hueco del espacio entre icono y
     texto también). */
  .count.closed {
    width: 0;
    margin-left: -7px;
    opacity: 0;
    transform: scale(0.4);
  }
  @media (max-width: 1120px) {
    .tab > span:not(.count) {
      display: none;
    }
    .brand {
      display: none;
    }
  }

  /* Búsqueda */
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    width: 230px;
    padding: 0 12px;
    border-radius: 999px;
    background: var(--surface-container);
    color: var(--on-surface-variant);
    transition:
      width var(--t-med) var(--ease-emph),
      background-color var(--t-fast) var(--ease),
      box-shadow var(--t-fast) var(--ease);
    flex: none;
  }
  .search:focus-within,
  .search.active {
    width: 290px;
    background: var(--surface-container-high);
  }
  .search:focus-within {
    box-shadow: 0 0 0 2px var(--primary);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: none;
    outline: none;
    color: var(--on-surface);
  }
  .search input::placeholder {
    color: var(--on-surface-variant);
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (max-width: 1320px) {
    /* Sin sitio de sobra, crecer le quitaría letras a las pestañas. */
    .search:focus-within,
    .search.active {
      width: 230px;
    }
    .many .brand {
      display: none;
    }
    .many .search {
      width: 210px;
    }
  }

  /* Botones de ventana. Estilo KDE (Breeze/Darkly): glifo fino, círculo al
     pasar el ratón y círculo rojo al cerrar. */
  .wb {
    width: 28px;
    height: 28px;
    /* Sin el relleno por defecto de <button> (6 px a cada lado): con él, el
       glifo de 18 px no cabe en el hueco y WebKit lo pega a la izquierda del
       hueco en vez de centrarlo, así que quedaba 1 px a la derecha. */
    padding: 0;
    display: grid;
    place-items: center;
    border-radius: 50%;
    color: var(--on-surface);
    transition:
      background-color var(--t-fast) var(--ease),
      color var(--t-fast) var(--ease),
      transform var(--t-fast) var(--ease);
  }
  .wb svg path {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .wb:active {
    transform: scale(0.9);
  }
  :global(html.pi) .style-kde .wb:not(.menu):hover {
    background: color-mix(in srgb, var(--on-surface) 16%, transparent);
  }
  :global(html.pi) .style-kde .wb.close:hover {
    background: #e95d5d;
    color: #fff;
  }
  :global(html.pi) .wb.menu:hover {
    transform: rotate(-8deg) scale(1.08);
  }
  /* Estilo GNOME (Adwaita): botones redondos con fondo suave. */
  .style-gnome .wb:not(.menu),
  .style-generic .wb:not(.menu) {
    width: 24px;
    height: 24px;
    background: color-mix(in srgb, var(--on-surface) 10%, transparent);
  }
  :global(html.pi) .style-gnome .wb:not(.menu):hover,
  :global(html.pi) .style-generic .wb:not(.menu):hover {
    background: color-mix(in srgb, var(--on-surface) 20%, transparent);
  }
  .style-gnome .side {
    gap: 10px;
    padding: 0 6px;
  }
</style>
