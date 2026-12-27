<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { api, type AppEntry, type SortOrder } from "../lib/api";
  import { CATEGORIES, categoryLabel } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import CardGrid from "../components/CardGrid.svelte";
  import Icon from "../components/Icon.svelte";
  import SkeletonGrid from "../components/SkeletonGrid.svelte";
  import Refresh from "../components/Refresh.svelte";
  import SourceFilter from "../components/SourceFilter.svelte";
  import Home from "./Home.svelte";
  import Search from "./Search.svelte";

  const PAGE = 48;
  /** Categoría cuyo contenido se ve: cambia cuando llegan los datos, así lo
   *  anterior sigue en pantalla mientras carga lo nuevo. */
  let shown = $state<string | null>(null);
  let list = $state<AppEntry[]>([]);
  let more = $state(false);
  let loadingMore = $state(false);
  let seq = 0;
  /** La lista no se pudo cargar (se ofrece reintentar). */
  let failed = $state<string | null>(null);
  let retry = $state(0);
  const ORDERS = $derived<{ id: SortOrder; label: string }[]>([
    { id: "popular", label: t("Populares") },
    ...(store.reviews ? [{ id: "rating" as const, label: t("Mejor valoradas") }] : []),
    { id: "name", label: t("A-Z") },
  ]);
  // Sin reseñas no hay valoraciones por las que ordenar.
  $effect(() => {
    if (!store.reviews && store.order === "rating") store.order = "popular";
  });
  const fetch = (cat: string, off: number) => api.browse(cat === "all" ? null : cat, $state.snapshot(store.sources), off, PAGE, store.order);

  let page: HTMLDivElement;
  /** Dónde estaba la portada, para volver al mismo punto. */
  let homeTop = 0;
  async function load(cat: string | null) {
    const my = ++seq;
    let l: AppEntry[];
    try {
      l = cat === null ? [] : await fetch(cat, 0);
    } catch (e) {
      if (my === seq) failed = String(e);
      return;
    }
    if (my !== seq) return;
    failed = null;
    const from = shown;
    if (from === null && cat !== null) homeTop = page.scrollTop;
    list = l;
    more = l.length === PAGE;
    shown = cat;
    if (from !== cat) requestAnimationFrame(() => (page.scrollTop = cat === null ? homeTop : 0));
  }

  async function loadMore() {
    if (shown === null || loadingMore) return;
    loadingMore = true;
    const my = seq;
    let l: AppEntry[];
    try {
      l = await fetch(shown, list.length);
    } catch (e) {
      more = false;
      store.showToast(String(e), "error");
      return;
    } finally {
      loadingMore = false;
    }
    if (my !== seq) return;
    list = [...list, ...l];
    more = l.length === PAGE;
  }

  $effect(() => {
    // Recarga al cambiar filtros, categoría, catálogo o instaladas.
    store.catalogTick;
    store.installedTick;
    store.sources;
    store.order;
    retry;
    load(store.category);
  });

  // Se piden más bastante antes de llegar al final: no se ve cargar.
  function onScroll() {
    if (more && page.scrollTop + page.clientHeight > page.scrollHeight - 1800) loadMore();
  }

  const searching = $derived(store.query.trim() !== "");
</script>

<div class="page browse" class:hidden={searching} bind:this={page} onscroll={onScroll} inert={searching}>
  <section class="hero">
    <div>
      <h1 class="page-title">{t("Explorar")}</h1>
      <p class="muted">{t("Todo lo que sale aquí va firmado, y la firma se comprueba al instalar.")}</p>
    </div>
    <div class="side"><SourceFilter /><Refresh run={() => store.refreshCatalog()} busy={store.catalogLoading} /></div>
  </section>

  <div class="chips cats">
    <button class="chip" class:on={store.category === null} aria-pressed={store.category === null} onclick={() => (store.category = null)}><Icon name="compass" size={16} />{t("Destacadas")}</button>
    <button class="chip" class:on={store.category === "all"} aria-pressed={store.category === "all"} onclick={() => (store.category = "all")}><Icon name="grid" size={16} />{t("Todas")}</button>
    {#each CATEGORIES as c}
      <button class="chip" class:on={store.category === c.id} aria-pressed={store.category === c.id} onclick={() => (store.category = c.id)}><Icon name={c.icon} size={16} />{t(c.label)}</button>
    {/each}
  </div>

  {#if store.catalogErrors.length && !store.catalogLoading && store.env?.sources.some((s) => s.status.count > 0)}
    <div class="stale" role="status">
      <Icon name="warn" size={16} />
      <span>{store.catalogErrors.some((e) => e.count > 0)
          ? t("{sources} no se ha podido actualizar: se muestra lo último que se guardó.", { sources: store.catalogErrors.map((e) => e.label).join(", ") })
          : t("{sources} no se ha podido cargar.", { sources: store.catalogErrors.map((e) => e.label).join(", ") })}</span>
      <button class="btn small text" title={store.catalogErrors.map((e) => e.error).join("\n")} onclick={() => store.reloadCatalog()}>{t("Reintentar")}</button>
    </div>
  {/if}
  {#if failed}
    <div class="empty">
      <Icon name="warn" />
      <p>{t("No se pudo cargar esta lista.")}</p>
      <p class="muted small">{failed}</p>
      <button class="btn tonal" onclick={() => retry++}><Icon name="refresh" size={18} />{t("Reintentar")}</button>
    </div>
  {/if}
  <div class="home" hidden={shown !== null || !!failed}><Home /></div>
  {#if shown !== null && !failed}
    {#key shown}
      <div class="content">
        <div class="list-head">
          <h2 class="section-title">{shown === "all" ? t("Todas las apps") : categoryLabel(shown)}</h2>
          <div class="sort" role="group" aria-label={t("Ordenar")}>
            {#each ORDERS as o}
              <button class="chip" class:on={store.order === o.id} aria-pressed={store.order === o.id} onclick={() => (store.order = o.id)}>{o.label}</button>
            {/each}
          </div>
        </div>
        {#if list.length}<CardGrid items={list} />{:else}<div class="empty"><Icon name="box" /><p>{t("No hay apps aquí con estas fuentes.")}</p></div>{/if}
      </div>
    {/key}
    {#if more}<div class="more" class:loading={loadingMore}><SkeletonGrid count={4} /></div>{/if}
  {/if}
</div>

{#if searching}
  <Search />
{/if}

<style>
  .stale {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 16px;
    padding: 4px 6px 4px 14px;
    border-radius: 12px;
    background: var(--surface-container);
    color: var(--on-surface-variant);
    font-size: 13px;
  }
  .stale span {
    flex: 1;
  }
  .browse.hidden {
    visibility: hidden;
  }
  .hero {
    display: flex;
    align-items: end;
    justify-content: space-between;
    gap: 20px;
    flex-wrap: wrap;
    margin-bottom: 18px;
  }
  .side {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .hero p {
    margin-top: 4px;
  }
  .cats {
    margin-top: 4px;
  }
  .content {
    animation: swap 220ms var(--ease) backwards;
  }
  @keyframes swap {
    from {
      opacity: 0;
    }
  }
  .list-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .sort {
    display: flex;
    gap: 6px;
    margin: 28px 0 14px;
  }
  .sort .chip {
    height: 28px;
    padding: 0 12px;
  }
  .more {
    margin-top: 14px;
  }
  /* Quedan debajo de lo que se ve: solo brillan mientras se carga. */
  .more:not(.loading) :global(.skeleton) {
    animation-play-state: paused;
  }
</style>
