<script lang="ts">
  import { t, tn } from "../lib/i18n.svelte";
  import type { AppEntry } from "../lib/api";
  import { SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import AppIcon from "./AppIcon.svelte";
  import Icon from "./Icon.svelte";
  import Wished from "./Wished.svelte";
  let { app, index = 0, animate = true }: { app: AppEntry; index?: number; animate?: boolean } = $props();
  const job = $derived(store.busy[`${app.source}:${app.id}`]);

  // Al pasar el ratón un momento se prepara la ficha y sus capturas.
  let hoverTimer: ReturnType<typeof setTimeout> | undefined;
  function enter() {
    clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => store.prefetch(app), 140);
  }
  function leave() {
    clearTimeout(hoverTimer);
  }
</script>

<Wished what={{ store: app.source, id: app.id, name: app.name, by: "", icon: app.icon, price: null }}>
<button class="app-card" class:animate style="--i:{Math.min(index, 28)}" onclick={() => store.openDetail(app)} onmouseenter={enter} onmouseleave={leave} onfocus={enter}>
  <div class="ico">
    <AppIcon src={app.icon} name={app.name} size={56} />
    {#if app.installed}<span class="have" title={t("Instalada")}><Icon name="check" size={12} /></span>{/if}
  </div>
  <div class="meta">
    <div class="name">{app.name}</div>
    <div class="summary">{app.summary || app.id}</div>
    <div class="tags">
      <span class="badge {app.source}" title={t("Se instala desde {source}", { source: SOURCE_SHORT[app.source] })}>{SOURCE_SHORT[app.source]}</span>
      {#each app.also ?? [] as s}<span class="badge {s} alt" title={t("También disponible en {source}", { source: SOURCE_SHORT[s] })}>{SOURCE_SHORT[s]}</span>{/each}
      {#if store.reviews && app.rating && app.rating_n >= 3}<span class="rating" title={tn(app.rating_n, "{n} voto en ODRS para este paquete", "{n} votos en ODRS para este paquete")}>★ {app.rating.toFixed(1)}</span>{/if}
      {#if job}<span class="badge ok">{job.state === "queued" ? t("En cola") : `${Math.round((job.progress ?? 0) * 100)} %`}</span>{/if}
    </div>
  </div>
  {#if job}
    <div class="bar" style="transform:scaleX({job.progress ?? 0})"></div>
  {/if}
</button>
</Wished>

<style>
  .app-card {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 0 14px;
    /* Todas igual de altas: las filas cuadran y la lista no da saltos. */
    height: 122px;
    /* Las que no se ven no se pintan. */
    content-visibility: auto;
    contain-intrinsic-size: auto 122px;
    min-width: 0;
    text-align: left;
    border-radius: var(--radius-m);
    background: var(--surface-container-low);
    box-shadow: var(--shadow-card);
    position: relative;
    overflow: hidden;
    transition:
      transform var(--t-med) var(--ease-emph),
      background-color var(--t-fast) var(--ease),
      box-shadow var(--t-med) var(--ease);
  }
  /* Entrada en cascada, una tarjeta tras otra. Solo transform y opacidad (no
     mueven la cuadrícula ni obligan a recalcular el diseño). */
  .app-card.animate {
    animation: appear 420ms var(--ease-emph) backwards;
    animation-delay: calc(var(--i) * 22ms);
  }
  :global(html.pi) .app-card:hover {
    transform: translateY(-3px);
    background: var(--card-hover);
    box-shadow: var(--shadow-lift);
  }
  :global(html.pi) .app-card:hover :global(img) {
    transform: scale(1.06) rotate(-2deg);
  }
  .app-card:active {
    transform: translateY(-1px) scale(0.99);
  }
  @keyframes appear {
    from {
      opacity: 0;
      transform: translateY(10px) scale(0.985);
    }
  }
  .ico {
    position: relative;
    flex: none;
  }
  .have {
    position: absolute;
    right: -5px;
    bottom: -3px;
    z-index: 2;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    color: var(--on-primary);
    background: var(--primary);
    /* Separa la marca del icono, sea del color que sea. */
    border: 2px solid var(--surface-container-low);
  }
  .meta {
    min-width: 0;
    flex: 1;
    display: grid;
    gap: 3px;
  }
  .name {
    font-weight: 600;
    font-size: 15px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* Sitio para el corazón. */
  :global(.wished:is(.kept, :hover, :focus-within)) .name {
    padding-right: 30px;
  }
  .summary {
    color: var(--on-surface-variant);
    font-size: 13px;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    line-height: 1.35;
  }
  .tags {
    display: flex;
    overflow: hidden;
    gap: 6px;
    margin-top: 3px;
  }
  .rating {
    font-size: 12px;
    font-weight: 600;
    color: var(--on-surface-variant);
    align-self: center;
    white-space: nowrap;
  }
  /* Otra fuente: en segundo plano, pero legible (sin bajar la opacidad). */
  .badge.alt {
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--outline-variant);
    color: var(--on-surface-variant);
  }
  .bar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 3px;
    background: var(--primary);
    transform-origin: left;
    transition: transform 300ms var(--ease);
  }
</style>
