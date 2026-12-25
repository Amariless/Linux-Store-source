<script lang="ts">
  import { num, t, tn } from "../../src/lib/i18n.svelte";
  import { mediaUrl } from "../../src/lib/api";
  import Icon from "../../src/components/Icon.svelte";
  import Wished from "../../src/components/Wished.svelte";
  import { seen } from "./actions";
  import { itch, platformName, type Item } from "./itch.svelte";

  let { item: i }: { item: Item } = $props();
  let broken = $state(false);
  const cover = $derived(broken ? null : mediaUrl(i.cover));
  const rating = $derived(itch.rating(i));
  const veil = $derived(itch.veil(i.url, i.adult));
  const have = $derived(!!itch.installed(i.url));
</script>

<Wished what={{ store: "itch", id: i.url, name: i.title, by: i.author, icon: i.cover, price: i.price }}>
<button class="game" onclick={() => (itch.game = i.url)} use:seen={() => (!rating || i.adult === null) && itch.look(i)}>
  <span class="cover" class:veil>
    {#if cover}<img src={cover} alt="" loading="lazy" decoding="async" draggable="false" onerror={() => (broken = true)} />{:else}{#if !veil}<Icon name="game" size={36} />{/if}{/if}
    {#if veil === "adult"}<span class="mark"><Icon name="hidden" size={16} />{t("Para adultos")}</span>{/if}
  </span>
  <span class="text">
    <span class="title">{i.title}</span>
    <span class="line">
      {#if i.author}<span class="by">{i.author}</span>{/if}
      {#if rating}<span class="rate" title={tn(rating[1], "{n} valoración en itch.io", "{n} valoraciones en itch.io", { n: num(rating[1]) })}><Icon name="star" size={13} />{num(rating[0], { maximumFractionDigits: 1 })}<span class="votes">({num(rating[1], { notation: "compact" })})</span></span>{/if}
    </span>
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
  .cover.veil {
    position: relative;
  }
  /* Tan borrosa que solo quedan los colores. */
  .veil img {
    filter: blur(26px) brightness(0.75);
    transform: scale(1.35);
  }
  .mark {
    position: absolute;
    display: inline-flex;
    gap: 6px;
    align-items: center;
    padding: 6px 12px;
    border-radius: 99px;
    background: rgb(0 0 0 / 0.62);
    color: #fff;
    font-size: 12.5px;
    font-weight: 600;
  }
  .line {
    display: flex;
    gap: 8px;
    align-items: baseline;
    justify-content: space-between;
  }
  .rate {
    display: inline-flex;
    flex: none;
    gap: 4px;
    align-items: center;
    font-size: 12.5px;
    font-weight: 600;
  }
  .votes {
    font-weight: 400;
    color: var(--on-surface-variant);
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
