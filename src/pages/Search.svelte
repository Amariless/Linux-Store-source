<script lang="ts">
  import { t, tn } from "../lib/i18n.svelte";
  import { api, type AppEntry } from "../lib/api";
  import { BY, store } from "../lib/store.svelte";
  import CardGrid from "../components/CardGrid.svelte";
  import Icon from "../components/Icon.svelte";
  import Refresh from "../components/Refresh.svelte";
  import SourceFilter from "../components/SourceFilter.svelte";

  let results = $state<AppEntry[]>([]);
  let searched = $state("");
  let failed = $state<string | null>(null);
  let onlyApps = $state(true);
  let seq = 0;
  let extra = $state(0);

  $effect(() => {
    const q = store.query.trim();
    const srcs = $state.snapshot(store.sources);
    store.catalogTick;
    store.installedTick;
    extra;
    const my = ++seq;
    if (!q) {
      results = [];
      searched = "";
      return;
    }
    // El índice es local: sin red ni espera real; solo un respiro al teclear.
    const t = setTimeout(async () => {
      try {
        const r = await api.search(q, srcs);
        if (my === seq) results = r;
        failed = null;
      } catch (e) {
        failed = String(e);
      }
      if (my === seq) searched = q;
    }, 40);
    return () => clearTimeout(t);
  });

  // La Snap Store no da su catálogo entero: lo que falte se le pide cuando se
  // deja de teclear, y los resultados se repiten si trae algo.
  $effect(() => {
    const q = store.query.trim();
    const srcs = $state.snapshot(store.sources);
    if (q.length < 3 || q.startsWith(BY) || !store.available.includes("snap") || store.isHidden("snap")) return;
    const t = setTimeout(async () => {
      const found = await api.searchOnline(q, srcs).catch(() => false);
      if (found && q === store.query.trim()) extra++;
    }, 600);
    return () => clearTimeout(t);
  });

  /** Se está viendo lo de alguien, no una búsqueda. */
  const who = $derived(searched.startsWith(BY) ? searched.slice(BY.length).trim() : "");
  const shown = $derived(onlyApps ? results.filter((r) => r.desktop) : results);
  const hidden = $derived(results.length - shown.length);
</script>

<!-- Resultados dentro de Explorar: aparece mientras haya texto en la barra. -->
<div class="page results">
  <div class="head">
    <h1 class="page-title">{who ? t("Todo lo de {name}", { name: who }) : t("Resultados")}</h1>
    <div class="filters">
      <SourceFilter />
      <button class="chip" class:on={onlyApps} aria-pressed={onlyApps} onclick={() => (onlyApps = !onlyApps)}><Icon name="monitor" size={16} />{t("Solo apps")}</button>
      <Refresh run={() => store.refreshCatalog()} busy={store.catalogLoading} />
    </div>
  </div>

  {#if !searched}
    <!-- La búsqueda local tarda milisegundos: no hace falta un aviso. -->
  {:else if failed}
    <div class="empty">
      <Icon name="warn" />
      <p>{t("No se pudo buscar.")}</p>
      <p class="muted small">{failed}</p>
    </div>
  {:else if shown.length === 0 && store.catalogLoading}
    <p class="muted" role="status">{t("El catálogo aún se está cargando: los resultados aparecerán solos.")}</p>
  {:else if shown.length === 0}
    <div class="empty">
      <Icon name="box" />
      <p>{t("Sin resultados para «{query}».", { query: who || searched })}</p>
      {#if hidden > 0}<button class="btn tonal" onclick={() => (onlyApps = false)}>{tn(hidden, "Ver {n} paquete que no es una app", "Ver {n} paquetes que no son apps")}</button>{/if}
      <button class="btn text" onclick={() => store.searchGithub(who || searched)}><Icon name="branch" size={18} />{t("Buscarlo en GitHub")}</button>
    </div>
  {:else}
    <p class="muted count">{who ? tn(shown.length, "{n} resultado", "{n} resultados") : tn(shown.length, "{n} resultado para «{query}»", "{n} resultados para «{query}»", { query: searched })}{#if hidden > 0} · <button class="link" onclick={() => (onlyApps = false)}>{tn(hidden, "{n} paquete más", "{n} paquetes más")}</button>{/if}</p>
    <CardGrid items={shown} />
  {/if}
</div>

<style>
  .results {
    animation: in 200ms var(--ease) backwards;
  }
  @keyframes in {
    from {
      opacity: 0;
    }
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
  .count {
    margin-bottom: 12px;
  }
  .link {
    color: var(--primary-text);
    padding: 0;
  }
  :global(html.pi) .link:hover {
    text-decoration: underline;
  }
</style>
