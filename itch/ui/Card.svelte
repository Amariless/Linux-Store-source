<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import { mediaUrl } from "../../src/lib/api";
  import Icon from "../../src/components/Icon.svelte";
  import Wished from "../../src/components/Wished.svelte";
  import { itch, platformName, type Item } from "./itch.svelte";

  let { item: i }: { item: Item } = $props();
  let broken = $state(false);
  const cover = $derived(broken ? null : mediaUrl(i.cover));
  const have = $derived(!!itch.installed(i.url));
</script>

<Wished what={{ store: "itch", id: i.url, name: i.title, by: i.author, icon: i.cover, price: i.price }}>
<button class="game" onclick={() => (itch.game = i.url)}>
  <span class="cover">
    {#if cover}<img src={cover} alt="" loading="lazy" decoding="async" draggable="false" onerror={() => (broken = true)} />{:else}<Icon name="game" size={36} />{/if}
  </span>
  <span class="text">
    <span class="title">{i.title}</span>
    <span class="by">{i.author}</span>
    {#if i.text}<span class="about">{i.text}</span>{/if}
    <span class="tags">
      {#if have}<span class="badge ok"><Icon name="check" size={12} />{t("Instalado")}</span>{/if}
      <!-- Con otras plataformas puestas, que se vea cuáles no son para Linux. -->
      {#if i.platforms.length && !i.platforms.includes("linux")}<span class="badge">{i.platforms.map(platformName).join(", ")}</span>{/if}
      <span class="badge">{i.price ?? t("Gratis")}{#if i.off}<s>{i.full}</s>{/if}</span>
      {#if i.off}<span class="badge ok">−{i.off} %</span>{/if}
    </span>
  </span>
</button>
</Wished>

<style>
  .game {
    display: flex;
    flex-direction: column;
    width: 100%;
    min-width: 0;
    height: 316px;
    padding: 0;
    text-align: left;
    border-radius: var(--radius-m);
    background: var(--surface-container-low);
    box-shadow: var(--shadow-card);
    overflow: hidden;
    content-visibility: auto;
    contain-intrinsic-size: auto 316px;
    transition:
      transform var(--t-med) var(--ease-emph),
      background-color var(--t-fast) var(--ease),
      box-shadow var(--t-med) var(--ease);
  }
  :global(html.pi) .game:hover {
    transform: translateY(-3px);
    background: var(--card-hover);
    box-shadow: var(--shadow-lift);
  }
  .cover {
    display: grid;
    flex: none;
    place-items: center;
    height: 176px;
    background: var(--surface-container-high);
    color: var(--on-surface-variant);
    overflow: hidden;
  }
  img {
    width: 100%;
    height: 176px;
    object-fit: cover;
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    padding: 12px 14px;
  }
  .title,
  .by {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-size: 15px;
    font-weight: 600;
  }
  .by {
    font-size: 12.5px;
    color: var(--on-surface-variant);
  }
  .about {
    display: -webkit-box;
    margin-top: 6px;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    flex: none;
    font-size: 13px;
    line-height: 1.35;
    color: var(--on-surface-variant);
  }
  .tags {
    display: flex;
    overflow: hidden;
    gap: 6px;
    margin-top: auto;
  }
</style>
