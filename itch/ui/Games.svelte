<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import { bytes } from "../../src/lib/format";
  import { store } from "../../src/lib/store.svelte";
  import AppIcon from "../../src/components/AppIcon.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import { openFolder, play } from "./actions";
  import { itch, type Game } from "./itch.svelte";

  /** Los juegos instalados, en la pestaña Instaladas. */
  let { games }: { games: Game[] } = $props();
  function open(g: Game) {
    // Con la tienda quitada no hay ficha que abrir.
    if (store.isHidden("itch")) return void (itch.options = g);
    itch.game = g.url;
    store.tab = "itch";
  }
</script>

<div class="list">
  {#each games as g (g.id)}
    {@const job = store.busy[`itch:${g.id}`]}
    <div class="row card">
      <button class="main" onclick={() => open(g)}>
        <AppIcon src={itch.veil(g.url) ? null : g.cover} name={g.title} size={44} />
        <span class="meta"><span class="name">{g.title}</span><span class="muted small">{g.author}</span></span>
      </button>
      {#if itch.updates.some((u) => u.id === g.id)}
        <button class="upd" title={t("Hay una versión nueva: ver actualizaciones")} onclick={() => (store.tab = "updates")}><Icon name="download" size={14} />{t("Actualización")}</button>
      {/if}
      {#if g.half && !job}<span class="badge warn" title={t("La última actualización no terminó. Actualízalo otra vez; si no se ofrece, desinstálalo e instálalo de nuevo: tus partidas se quedan.")}>{t("A medias")}</span>{/if}
      {#if !g.isolated}<span class="badge warn" title={t("Puede ver y cambiar tus archivos")}>{t("Sin aislar")}</span>{/if}
      <span class="badge store">itch.io</span>
      <span class="muted small size">{bytes(g.size)}</span>
      {#if job}
        <span class="muted small" role="status">{Math.round((job.progress ?? 0) * 100)} %</span>
      {:else}
        {#if g.targets.length}<button class="btn small tonal" title={t("Abrir {name}", { name: g.title })} onclick={() => play(g)}><Icon name="external" size={16} />{t("Abrir")}</button>{/if}
        <button class="icon-btn" title={t("Abrir la carpeta de {name}", { name: g.title })} aria-label={t("Abrir la carpeta de {name}", { name: g.title })} onclick={() => openFolder(g)}><Icon name="folder" size={18} /></button>
        <button class="icon-btn" title={t("Opciones de {name}", { name: g.title })} aria-label={t("Opciones de {name}", { name: g.title })} onclick={() => (itch.options = g)}><Icon name="cog" size={18} /></button>
        <button class="icon-btn remove" title={t("Desinstalar {name}", { name: g.title })} aria-label={t("Desinstalar {name}", { name: g.title })} onclick={() => (itch.removing = g)}><Icon name="trash" size={18} /></button>
      {/if}
    </div>
  {/each}
</div>

<style>
  .list {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
  }
  .row {
    display: flex;
    gap: 12px;
    align-items: center;
    padding: 8px 14px 8px 8px;
    transition: background-color var(--t-fast) var(--ease);
  }
  :global(html.pi) .row:hover {
    background: var(--card-hover);
  }
  .main {
    display: flex;
    flex: 1;
    gap: 12px;
    align-items: center;
    min-width: 0;
    padding: 4px;
    border-radius: 12px;
    text-align: left;
  }
  .meta {
    display: grid;
    min-width: 0;
  }
  .name {
    font-weight: 600;
  }
  .name,
  .small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .small {
    font-size: 12px;
  }
  .size {
    width: 64px;
    text-align: right;
  }
  .upd {
    display: inline-flex;
    gap: 4px;
    align-items: center;
    height: 24px;
    padding: 0 8px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    background: var(--primary-container);
    color: var(--on-primary-container);
  }
  .icon-btn {
    width: 34px;
    height: 34px;
  }
  :global(html.pi) .remove:hover {
    background: var(--error-container);
    color: var(--on-error-container);
  }
  /* Ventana estrecha: el nombre se tiene que leer. La tienda ya la dice el
     título; si aun así no cabe todo, los botones bajan. */
  @media (max-width: 900px) {
    .row {
      flex-wrap: wrap;
      justify-content: end;
      row-gap: 4px;
    }
    .main {
      flex-basis: 200px;
    }
    .store,
    .size {
      display: none;
    }
  }
</style>
