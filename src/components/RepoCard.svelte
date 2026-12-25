<script lang="ts">
  import { i18n, t } from "../lib/i18n.svelte";
  import type { GhRepo } from "../lib/api";
  import { compact, KIND_SHORT, langColor } from "../lib/github.svelte";
  import { store } from "../lib/store.svelte";
  import AppIcon from "./AppIcon.svelte";
  import Icon from "./Icon.svelte";
  import Wished from "./Wished.svelte";

  let { repo: r, index = 0, animate = true }: { repo: GhRepo; index?: number; animate?: boolean } = $props();
  const lang = $derived(r.languages[0]?.[0] ?? r.language);
  const full = (n: number) => n.toLocaleString(i18n.locale);
</script>

<Wished what={{ store: "github", id: r.full_name, name: r.name, by: r.owner, icon: r.icon ?? r.avatar, price: null }}>
<button class="repo" class:animate style="--i:{Math.min(index, 24)}" onclick={() => (store.repo = r.full_name)}>
  <span class="top">
    <AppIcon src={r.icon ?? r.avatar} backup={r.icon ? r.avatar : null} name={r.name} size={48} person={!r.icon} />
    <span class="who">
      <span class="name">{r.name}</span>
      <span class="owner">{r.owner}</span>
    </span>
  </span>
  <span class="summary">{r.description}</span>
  <span class="tags">
    {#if r.abandoned}<span class="badge warn" title={r.archived ? t("El autor ha archivado el proyecto: ya no recibe arreglos.") : t("Lleva más de dos años sin cambios ni versiones nuevas.")}>{t("Abandonado")}</span>{/if}
    {#if r.signed}<span class="badge ok" title={t("Publica una firma o un certificado de origen de sus archivos.")}><Icon name="shield" size={12} />{t("Con firma")}</span>
    {:else if r.kinds.length}<span class="badge" title={t("No hay forma de comprobar quién hizo sus archivos.")}>{t("Sin firma")}</span>{/if}
    {#each r.kinds as k}<span class="badge">{KIND_SHORT[k] ?? k}</span>{/each}
    {#if r.flathub}<span class="badge flatpak">Flathub</span>{/if}
  </span>
  <span class="facts">
    <span class="fact" title={t("{n} estrellas en GitHub", { n: full(r.stars) })}><Icon name="star" size={15} />{compact(r.stars)}</span>
    {#if r.downloads}<span class="fact" title={t("{n} descargas de su última versión", { n: full(r.downloads) })}><Icon name="download" size={15} />{compact(r.downloads)}</span>{/if}
    {#if lang}<span class="lang"><i style="background:{langColor(lang)}"></i><span>{lang}</span></span>{/if}
  </span>
</button>
</Wished>

<style>
  .repo {
    display: flex;
    flex-direction: column;
    width: 100%;
    min-width: 0;
    height: 196px;
    padding: 16px 16px 12px;
    text-align: left;
    border-radius: var(--radius-m);
    background: var(--surface-container-low);
    box-shadow: var(--shadow-card);
    overflow: hidden;
    content-visibility: auto;
    contain-intrinsic-size: auto 196px;
    transition:
      transform var(--t-med) var(--ease-emph),
      background-color var(--t-fast) var(--ease),
      box-shadow var(--t-med) var(--ease);
  }
  .repo.animate {
    animation: appear 420ms var(--ease-emph) backwards;
    animation-delay: calc(var(--i) * 22ms);
  }
  :global(html.pi) .repo:hover {
    transform: translateY(-3px);
    background: var(--card-hover);
    box-shadow: var(--shadow-lift);
  }
  @keyframes appear {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }
  .top {
    display: flex;
    gap: 12px;
    align-items: center;
  }
  .who {
    display: grid;
    flex: 1;
    min-width: 0;
  }
  .name {
    font-size: 15px;
    font-weight: 600;
  }
  .owner {
    font-size: 12.5px;
    color: var(--on-surface-variant);
  }
  /* Sitio para el corazón. */
  :global(.wished:is(.kept, :hover, :focus-within)) .who {
    padding-right: 26px;
  }
  .name,
  .owner,
  .lang span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .summary {
    display: -webkit-box;
    margin-top: 10px;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    flex: none;
    font-size: 13px;
    line-height: 1.4;
    color: var(--on-surface-variant);
  }
  .tags {
    display: flex;
    gap: 6px;
    margin: auto 0 10px;
    overflow: hidden;
  }
  .facts {
    display: flex;
    gap: 16px;
    align-items: center;
    padding-top: 10px;
    border-top: 1px solid color-mix(in srgb, var(--outline-variant) 60%, transparent);
    font-size: 13px;
  }
  .fact {
    display: inline-flex;
    gap: 5px;
    align-items: center;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .fact :global(svg) {
    color: var(--on-surface-variant);
  }
  .lang {
    display: inline-flex;
    gap: 6px;
    align-items: center;
    min-width: 0;
    margin-left: auto;
    color: var(--on-surface-variant);
  }
  i {
    flex: none;
    width: 10px;
    height: 10px;
    border-radius: 50%;
  }
</style>
