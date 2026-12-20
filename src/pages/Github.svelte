<script lang="ts">
  import { i18n, t, tn } from "../lib/i18n.svelte";
  import { api, type GhRepo } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import AppIcon from "../components/AppIcon.svelte";
  import Icon from "../components/Icon.svelte";
  import RepoDetail from "../components/RepoDetail.svelte";
  import SkeletonGrid from "../components/SkeletonGrid.svelte";

  let repos = $state<GhRepo[] | null>(null);
  let error = $state<string | null>(null);
  /** Lo que se está enseñando (null = aún nada). */
  let shown = $state<string | null>(null);
  let seq = 0;

  async function load(q: string) {
    const my = ++seq;
    shown = q;
    repos = null;
    error = null;
    try {
      const r = await api.ghSearch(q);
      if (my === seq) repos = r;
    } catch (e) {
      if (my === seq) error = String(e);
    }
  }
  // Nada de red hasta que se abre la pestaña (App la monta antes, oculta).
  $effect(() => {
    if (store.tab === "github" && store.ghQuery !== shown) load(store.ghQuery);
  });

  const compact = $derived(new Intl.NumberFormat(i18n.locale, { notation: "compact", maximumFractionDigits: 1 }));
</script>

<div class="page">
  <p class="caution" role="note">
    <Icon name="warn" size={22} />
    <span>
      <strong>{t("Casi ningún proyecto de GitHub firma sus archivos: podrías descargar algo malicioso.")}</strong>
      {t("Asegúrate de que confías en el autor antes de instalar nada. Tener muchas estrellas no significa que sea seguro.")}
    </span>
  </p>

  <h1 class="page-title">{store.ghQuery ? t("Resultados en GitHub") : t("Proyectos con AppImage")}</h1>
  <p class="muted lead">
    {#if store.ghQuery && repos}{tn(repos.length, "{n} resultado para «{query}»", "{n} resultados para «{query}»", { query: store.ghQuery })}
    {:else}{t("Busca por nombre arriba, o pega la dirección de un proyecto.")}{/if}
  </p>

  {#if error}
    <div class="empty">
      <Icon name="warn" />
      <p class="selectable">{error}</p>
      <button class="btn tonal" onclick={() => load(store.ghQuery)}>{t("Reintentar")}</button>
    </div>
  {:else if !repos}
    <SkeletonGrid />
  {:else if !repos.length}
    <div class="empty"><Icon name="box" /><p>{t("Sin resultados para «{query}».", { query: store.ghQuery })}</p></div>
  {:else}
    <div class="grid">
      {#each repos as r, i (r.full_name)}
        <button class="repo" style="--i:{Math.min(i, 24)}" onclick={() => (store.repo = r.full_name)}>
          <AppIcon src={r.avatar} name={r.name} size={44} />
          <span class="meta">
            <span class="name">{r.name}</span>
            <span class="owner">{r.owner}</span>
            <span class="summary">{r.description}</span>
            <span class="facts">
              {tn(r.stars, "{n} estrella", "{n} estrellas", { n: compact.format(r.stars) })}
              {#if r.archived}<span class="badge">{t("Archivado")}</span>{/if}
            </span>
          </span>
        </button>
      {/each}
    </div>
  {/if}
</div>

{#if store.repo}
  {#key store.repo}<RepoDetail name={store.repo} />{/key}
{/if}

<style>
  .caution {
    display: flex;
    gap: 14px;
    align-items: start;
    margin-bottom: 28px;
    padding: 14px 18px;
    border-radius: var(--radius-m);
    background: var(--error-container);
    color: var(--on-error-container);
    line-height: 1.5;
  }
  .caution :global(svg) {
    flex: none;
  }
  .caution strong {
    font-weight: 600;
  }
  .lead {
    margin: 4px 0 18px;
  }
  .repo {
    display: flex;
    gap: 14px;
    align-items: start;
    min-width: 0;
    height: 148px;
    padding: 16px;
    text-align: left;
    border-radius: var(--radius-m);
    background: var(--surface-container-low);
    box-shadow: var(--shadow-card);
    overflow: hidden;
    content-visibility: auto;
    contain-intrinsic-size: auto 148px;
    transition:
      transform var(--t-med) var(--ease-emph),
      background-color var(--t-fast) var(--ease),
      box-shadow var(--t-med) var(--ease);
    animation: appear 420ms var(--ease-emph) backwards;
    animation-delay: calc(var(--i) * 22ms);
  }
  :global(html.pi) .repo:hover {
    transform: translateY(-3px);
    background: var(--surface-container);
    box-shadow: var(--shadow-lift);
  }
  @keyframes appear {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }
  .repo :global(img) {
    border-radius: 12px;
  }
  .meta {
    display: grid;
    flex: 1;
    min-width: 0;
  }
  .name {
    font-size: 15px;
    font-weight: 600;
  }
  .owner {
    font-size: 12px;
    color: var(--on-surface-variant);
  }
  .name,
  .owner {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .summary {
    display: -webkit-box;
    margin-top: 6px;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font-size: 13px;
    line-height: 1.35;
    color: var(--on-surface-variant);
  }
  .facts {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-top: 8px;
    font-size: 12px;
    color: var(--on-surface-variant);
  }
</style>
