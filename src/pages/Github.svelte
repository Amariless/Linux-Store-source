<script lang="ts">
  import { num, t, tn } from "../lib/i18n.svelte";
  import { api, type GhPage, type GhRepo, type GhSort } from "../lib/api";
  import { CATEGORIES, categoryLabel, date } from "../lib/format";
  import { loadColors, ORDERS, type GhList, type GhOrder } from "../lib/github.svelte";
  import { store } from "../lib/store.svelte";
  import Icon from "../components/Icon.svelte";
  import Refresh from "../components/Refresh.svelte";
  import RepoCard from "../components/RepoCard.svelte";
  import RepoDetail from "../components/RepoDetail.svelte";
  import Shelf from "../components/Shelf.svelte";
  import SkeletonGrid from "../components/SkeletonGrid.svelte";

  const PAGE = 36;
  let page: HTMLDivElement;

  // ---------- Portada ----------
  let shelves = $state.raw<{ id: string; title: string; list: Partial<GhList>; repos: GhRepo[] }[]>([]);
  let day = $state("");
  async function loadHome() {
    const want: { id: string; title: string; list: Partial<GhList> }[] = [
      { id: "downloads", title: t("Más descargados"), list: { order: "downloads" } },
      { id: "stars", title: t("Más estrellas"), list: { order: "stars" } },
      { id: "rising", title: t("En auge"), list: { order: "rising" } },
      { id: "signed", title: t("Publican firma"), list: { order: "stars", signed: true } },
      { id: "updated", title: t("Recién actualizados"), list: { order: "updated" } },
      ...["Game", "AudioVideo", "Development"].map((c) => ({ id: c, title: categoryLabel(c), list: { category: c, order: "stars" as GhOrder } })),
    ];
    const pages = await Promise.all(want.map((w) => api.ghBrowse({ order: "stars", ...w.list, limit: 18 })));
    day = pages[0].date;
    shelves = want.map((w, i) => ({ ...w, repos: pages[i].repos }));
  }

  // ---------- Listas y búsqueda ----------
  let repos = $state.raw<GhRepo[] | null>(null);
  let total = $state(0);
  let more = $state(false);
  let moreBusy = $state(false);
  let languages = $state.raw<[string, number][]>([]);
  let error = $state<string | null>(null);
  /** Filtros de la búsqueda en todo GitHub. */
  let sort = $state<GhSort>("");
  let searchLang = $state<string | null>(null);
  let pageNo = 1;
  let seq = 0;
  const list = $derived(store.ghList);
  // The chosen language stays in the list even when the other filters leave none of it.
  const langOptions = $derived(list?.language && !languages.some(([l]) => l === list.language) ? [[list.language, 0] as [string, number], ...languages] : languages);
  const searching = $derived(!!store.ghQuery);

  /** `fresh`: lo mismo otra vez, sin quitar lo que hay hasta que llegue. */
  async function load(next = false, fresh = false) {
    const my = next ? seq : ++seq;
    if (fresh) pageNo = 1;
    else if (!next) {
      repos = null;
      error = null;
      pageNo = 1;
    }
    try {
      if (searching) {
        const r = await api.ghSearch(store.ghQuery, searchLang, sort, next ? pageNo + 1 : 1, fresh);
        if (my !== seq) return;
        if (next) pageNo++;
        error = null;
        add(r.repos, next);
        total = r.total;
        more = r.more;
      } else if (list) {
        const r: GhPage = await api.ghBrowse({ ...$state.snapshot(list), offset: next ? (repos?.length ?? 0) : 0, limit: PAGE });
        if (my !== seq) return;
        add(r.repos, next);
        total = r.total;
        languages = r.languages;
        counts = { active: r.active, abandoned: r.abandoned };
        day = r.date;
        more = (repos?.length ?? 0) < total;
      }
    } catch (e) {
      if (my !== seq) return;
      if (next || (fresh && repos)) store.showToast(String(e), "error");
      else error = String(e);
    }
  }
  function add(v: GhRepo[], next: boolean) {
    const have = new Set(next ? repos?.map((r) => r.full_name) : []);
    repos = [...(next ? (repos ?? []) : []), ...v.filter((r) => !have.has(r.full_name))];
  }
  async function loadMore() {
    if (moreBusy || !more || !repos) return;
    moreBusy = true;
    await load(true);
    moreBusy = false;
  }

  async function refresh() {
    if (searching || list) return load(false, true);
    await loadHome();
    error = null;
  }

  // Nada hasta que se abre la pestaña (App la monta antes, oculta).
  let key = "";
  $effect(() => {
    if (store.tab !== "github") return;
    loadColors();
    const k = searching ? JSON.stringify([store.ghQuery, sort, searchLang]) : list ? JSON.stringify(list) : "home";
    if (k === key) return;
    key = k;
    if (page) page.scrollTop = 0;
    if (k === "home") loadHome().catch((e) => (error = String(e)));
    else load();
  });
  // Otra búsqueda empieza sin los filtros de la anterior.
  let last = "";
  let nextLang: string | null = null;
  $effect.pre(() => {
    if (store.ghQuery !== last) {
      last = store.ghQuery;
      sort = "";
      searchLang = nextLang;
      nextLang = null;
    }
  });

  /** Las listas del catálogo no gastan consultas: se alargan solas. */
  function onScroll() {
    if (!searching && list && page.scrollTop + page.clientHeight > page.scrollHeight - 1400) loadMore();
  }

  /** Lo último elegido en los filtros: con eso se empieza la próxima vez. */
  const SAVED = "github-filter";
  type Kept = Pick<GhList, "order" | "language"> & { signed?: boolean; unsigned?: boolean };
  function kept(): Partial<Kept> {
    try {
      const v = JSON.parse(localStorage.getItem(SAVED) ?? "{}");
      return { order: ORDERS.some((o) => o.id === v.order) ? v.order : "stars", signed: v.signed === true, unsigned: v.unsigned === true, language: typeof v.language === "string" ? v.language : null };
    } catch {
      return {};
    }
  }
  /** Un filtro elegido a mano. */
  function choose(l: Partial<GhList>) {
    set(l);
    const n = store.ghList;
    if (n) localStorage.setItem(SAVED, JSON.stringify({ order: n.order, signed: !!n.signed, unsigned: !!n.unsigned, language: n.language }));
  }
  const unfilter = () => (searching ? (searchLang = null) : choose({ signed: false, unsigned: false, language: null }));

  const open = (l: Partial<GhList>) => {
    store.ghInput = store.ghQuery = "";
    store.ghList = { category: null, order: "stars", signed: false, language: null, ...l };
  };
  // AppImageHub: mismos proyectos y misma ficha, otra lista. Empieza por lo
  // que sigue vivo; lo abandonado está en su propio apartado.
  const hub = $derived(!!list?.hub && !searching);
  const openHub = () => open({ hub: true, state: "active" });
  let counts = $state({ active: 0, abandoned: 0 });
  const sign = $derived(list?.signed ? "yes" : list?.unsigned ? "no" : "");
  const set = (l: Partial<GhList>) => list && (store.ghList = { ...list, ...l });
  function home() {
    store.ghInput = store.ghQuery = "";
    store.ghList = null;
  }
  const SORTS = $derived<{ id: GhSort; label: string }[]>([
    { id: "", label: t("Más parecidos") },
    { id: "stars", label: t("Más estrellas") },
    { id: "updated", label: t("Recién actualizados") },
    { id: "forks", label: t("Más copiados") },
  ]);
  const COMMON = ["C", "C#", "C++", "Dart", "Go", "Java", "JavaScript", "Kotlin", "Python", "Rust", "Swift", "TypeScript", "Vala", "Zig"];
  const topic = $derived(store.ghQuery.match(/^topic:([\w-]+)$/)?.[1]);
  const author = $derived(store.ghQuery.match(/^user:([\w-]+)$/)?.[1]);
  /** Lo mismo que se está viendo, pero en todo GitHub. */
  const TOPIC: Record<string, string> = { Game: "game", AudioVideo: "music", Graphics: "graphics", Office: "productivity", Network: "network", Development: "developer-tools", Education: "education", Science: "science", System: "system", Utility: "utility" };
  function wider() {
    if (!list) return;
    nextLang = list.language;
    store.searchGithub(`topic:${list.category ? TOPIC[list.category] : "appimage"} topic:linux`);
  }
</script>

<div class="page" bind:this={page} onscroll={onScroll}>
  {#if !(list?.signed && !searching)}<p class="caution" role="note">
    <Icon name="warn" size={20} />
    <span>
      <strong>{t("Casi ningún proyecto de GitHub firma sus archivos: podrías descargar algo malicioso.")}</strong>
      {t("Asegúrate de que confías en el autor antes de instalar nada. Tener muchas estrellas no significa que sea seguro.")}
    </span>
  </p>{/if}

  <div class="top">
  {#if !store.isHidden("appimagehub")}
    <div class="seg" role="group" aria-label={t("Lista")}>
      <button class:on={!hub} aria-pressed={!hub} onclick={home}><Icon name="branch" size={16} />GitHub</button>
      <button class:on={hub} aria-pressed={hub} onclick={openHub}><Icon name="box" size={16} />AppImageHub</button>
    </div>
  {/if}
    <Refresh run={refresh} />
  </div>

  <div class="chips cats">
    {#if !hub}<button class="chip" class:on={!list && !searching} aria-pressed={!list && !searching} onclick={home}><Icon name="compass" size={16} />{t("Destacados")}</button>{/if}
    <button class="chip" class:on={!!list && !list.category && !searching} aria-pressed={!!list && !list.category && !searching} onclick={() => (hub ? set({ category: null, language: null }) : open(kept()))}><Icon name="grid" size={16} />{t("Todos")}</button>
    {#each CATEGORIES as c}
      <button class="chip" class:on={list?.category === c.id && !searching} aria-pressed={list?.category === c.id && !searching} onclick={() => open({ ...(list ?? kept()), language: null, category: c.id })}><Icon name={c.icon} size={16} />{t(c.label)}</button>
    {/each}
  </div>

  {#if searching}
    <div class="head">
      <div>
        <h1 class="page-title">{topic ? t("Tema: {name}", { name: topic }) : author ? t("Todo lo de {name}", { name: author }) : t("Resultados en GitHub")}</h1>
        <p class="muted">{#if repos}{tn(total, "{n} proyecto", "{n} proyectos", { n: num(total) })}{topic || author ? "" : ` · «${store.ghQuery}»`}{:else}{t("Buscando en GitHub…")}{/if}</p>
        <p class="muted">{t("GitHub no dice para qué sistema es cada proyecto: al abrirlo se ve si trae algo para Linux.")}</p>
      </div>
      <div class="tools">
        <select bind:value={searchLang} aria-label={t("Lenguaje")}>
          <option value={null}>{t("Todos los lenguajes")}</option>
          {#each COMMON as l}<option value={l}>{l}</option>{/each}
        </select>
        {#if searchLang}<button class="btn small text" onclick={unfilter}>{t("Quitar filtros")}</button>{/if}
        <select bind:value={sort} aria-label={t("Ordenar")}>{#each SORTS as s}<option value={s.id}>{s.label}</option>{/each}</select>
      </div>
    </div>
  {:else if list}
    <div class="head">
      <div>
        <h1 class="page-title">{list.category ? categoryLabel(list.category) : hub ? "AppImageHub" : t("Todos los proyectos")}</h1>
        <p class="muted">{#if repos}{tn(total, "{n} proyecto que se puede instalar aquí", "{n} proyectos que se pueden instalar aquí", { n: num(total) })}{:else}&nbsp;{/if}</p>
      </div>
      <div class="tools">
        {#if hub}
          <div class="seg" role="group" aria-label={t("Mantenimiento")}>
            <button class:on={list.state === "active"} aria-pressed={list.state === "active"} onclick={() => set({ state: "active", language: null })}>{t("Con mantenimiento")}{#if repos}<span class="n">{num(counts.active)}</span>{/if}</button>
            <button class:on={list.state === "abandoned"} aria-pressed={list.state === "abandoned"} onclick={() => set({ state: "abandoned", language: null })}>{t("Abandonados")}{#if repos}<span class="n">{num(counts.abandoned)}</span>{/if}</button>
          </div>
        {/if}
        {#if sign || list.language}<button class="btn small text" onclick={unfilter}>{t("Quitar filtros")}</button>{/if}
        <select bind:value={() => sign, (v) => choose({ signed: v === "yes", unsigned: v === "no" })} aria-label={t("Firma")} title={t("El proyecto publica una firma o un certificado de origen. Linux Store avisa de que existe, pero no la comprueba.")}>
          <option value="">{t("Con y sin firma")}</option>
          <option value="yes">{t("Con firma")}</option>
          <option value="no">{t("Sin firma")}</option>
        </select>
        <select bind:value={() => list.language, (v) => choose({ language: v })} aria-label={t("Lenguaje")}>
          <option value={null}>{t("Todos los lenguajes")}</option>
          {#each langOptions as [l, n]}<option value={l}>{l} ({n})</option>{/each}
        </select>
        <select bind:value={() => list.order, (v) => choose({ order: v })} aria-label={t("Ordenar")}>{#each ORDERS as o}<option value={o.id}>{t(o.label)}</option>{/each}</select>
      </div>
    </div>
  {/if}

  {#if hub}
    <p class="muted about">
      {list?.state === "abandoned"
        ? t("El autor los ha archivado o llevan más de dos años sin cambios. Pueden no abrirse en un sistema actual y sus fallos no se arreglan.")
        : t("AppImageHub es la lista de la comunidad de AppImage. No revisa ni firma los programas: cada archivo viene del proyecto de su autor en GitHub.")}
    </p>
  {/if}
  {#if error}
    <div class="empty">
      <Icon name="warn" />
      <p class="selectable">{error}</p>
      <button class="btn tonal" onclick={() => (searching || list ? load() : loadHome())}>{t("Reintentar")}</button>
      <button class="btn text" onclick={() => store.openJournal()}><Icon name="folder" size={18} />{t("Abrir el registro")}</button>
    </div>
  {:else if !searching && !list}
    {#each shelves as s (s.id)}
      <Shelf title={s.title} items={s.repos} min={300} onmore={() => open(s.list)}>
        {#snippet card(r: GhRepo)}<RepoCard repo={r} animate={false} />{/snippet}
      </Shelf>
    {:else}<div style="height:24px"></div><SkeletonGrid />{/each}
  {:else if !repos}
    <SkeletonGrid />
  {:else if !repos.length}
    <div class="empty">
      <Icon name="box" />
      <p>{searching ? t("Sin resultados para «{query}».", { query: store.ghQuery }) : t("Nada que mostrar con estos filtros.")}</p>
      {#if !searching}<button class="btn tonal" onclick={wider}><Icon name="search" size={18} />{t("Buscar más en todo GitHub")}</button>{/if}
    </div>
  {:else}
    <div class="grid repos">
      {#each repos as r, i (r.full_name)}<RepoCard repo={r} index={i % PAGE} />{/each}
    </div>
    <div class="end">
      {#if more}<button class="btn tonal" disabled={moreBusy} onclick={loadMore}>{moreBusy ? t("Cargando…") : t("Cargar más")}</button>
      {:else if !searching}<button class="btn tonal" onclick={wider}><Icon name="search" size={18} />{t("Buscar más en todo GitHub")}</button>{/if}
    </div>
  {/if}
  {#if !searching && day}<p class="muted foot">{t("Lista reunida el {date}. Al abrir un proyecto se consultan sus datos de ahora.", { date: date(day) })}</p>{/if}
</div>

{#if store.repo}
  {#key store.repo}<RepoDetail name={store.repo} />{/key}
{/if}

<style>
  .seg {
    display: inline-flex;
    margin-bottom: 14px;
    padding: 3px;
    border-radius: 12px;
    background: var(--surface-container);
  }
  .tools .seg {
    height: 32px;
    margin: 0;
    padding: 2px;
    border-radius: 10px;
  }
  .seg button {
    display: flex;
    gap: 7px;
    align-items: center;
    height: 32px;
    padding: 0 16px;
    border-radius: 9px;
    font-size: 13px;
    font-weight: 500;
    color: var(--on-surface-variant);
  }
  .tools .seg button {
    height: 28px;
    padding: 0 12px;
    border-radius: 8px;
  }
  .seg button.on {
    background: var(--selected);
    color: var(--on-selected);
  }
  .n {
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    opacity: 0.8;
  }
  .about {
    max-width: 82ch;
    margin: -6px 0 18px;
    font-size: 13px;
  }
  .caution {
    display: flex;
    gap: 12px;
    align-items: start;
    margin-bottom: 18px;
    padding: 11px 16px;
    border-radius: var(--radius-m);
    background: var(--error-container);
    color: var(--on-error-container);
    font-size: 13.5px;
    line-height: 1.45;
  }
  .caution :global(svg) {
    flex: none;
  }
  .caution strong {
    font-weight: 600;
  }
  .top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    margin-bottom: 14px;
  }
  .top .seg {
    margin: 0;
  }
  .top > :global(.refresh) {
    margin-left: auto;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    gap: 14px 24px;
    align-items: end;
    justify-content: space-between;
    margin: 26px 0 18px;
  }
  .tools {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  select {
    height: 32px;
    max-width: 220px;
    padding: 0 10px;
    border: 1px solid var(--outline-variant);
    border-radius: 10px;
    background: var(--surface-container);
    color: var(--on-surface);
    font: inherit;
    font-size: 13px;
  }
  .repos {
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
  }
  .end {
    display: grid;
    place-items: center;
    margin-top: 28px;
  }
  .foot {
    margin-top: 28px;
    font-size: 12.5px;
    text-align: center;
  }
</style>
