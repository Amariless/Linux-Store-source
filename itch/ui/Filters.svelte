<script lang="ts">
  import { num, t } from "../../src/lib/i18n.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import Popover from "../../src/components/Popover.svelte";
  import Tags from "./Tags.svelte";
  import { itch, LINUX, NONE, orderName, platformName, priceName, tagName } from "./itch.svelte";

  /** Los filtros que valen para lo que se está viendo: la biblioteca y la
   *  búsqueda no tienen todos. */
  let { price = true, tags = true, order = true }: { price?: boolean; tags?: boolean; order?: boolean } = $props();
  const s = $derived(itch.status);
  const f = $derived(itch.filter ?? NONE);
  const all = $derived(s?.platforms ?? []);
  const some = $derived(itch.platforms);
  const usual = $derived(some.join() === LINUX.join());

  function platform(p: string) {
    const now = some.length ? some : [];
    const next = now.includes(p) ? now.filter((x) => x !== p) : all.filter((x) => x === p || now.includes(x));
    // Todas marcadas es lo mismo que no filtrar.
    itch.setPlatforms(next.length === all.length ? [] : next);
  }
  /** «Hasta 12,50»: con coma o con punto. */
  function limit(e: Event) {
    const v = parseFloat((e.currentTarget as HTMLInputElement).value.replace(",", "."));
    itch.set({ max: Number.isFinite(v) && v >= 0 ? v : null });
  }
  const MIN = [3, 3.5, 4, 4.5];
  const minName = (n: number) => t("{n} o más", { n: num(n) });
  const chips = $derived([
    ...(usual ? [] : [{ name: some.length ? some.map(platformName).join(", ") : t("Todas las plataformas"), off: () => itch.setPlatforms(LINUX) }]),
    ...(price && f.price ? [{ name: priceName(f.price), off: () => itch.set({ price: "" }) }] : []),
    ...(price && f.max !== null ? [{ name: t("Hasta {price} $", { price: f.max }), off: () => itch.set({ max: null }) }] : []),
    ...(price && f.min !== null ? [{ name: `★ ${minName(f.min)}`, off: () => itch.set({ min: null }) }] : []),
    ...(tags ? f.tags.map((x) => ({ name: tagName(x), off: () => itch.set({ tags: f.tags.filter((y) => y !== x) }) })) : []),
  ]);
</script>

{#if s}
  <div class="filters">
    <Popover label={t("Plataformas")} value={some.length ? some.map(platformName).join(", ") : t("Cualquiera")} on={!usual} width={240}>
      {#snippet children()}
        <label class="opt"><input type="checkbox" checked={!some.length} onchange={(e) => (itch.setPlatforms(some.length ? [] : LINUX), (e.currentTarget.checked = !itch.platforms.length))} />{t("Cualquiera")}</label>
        <hr />
        {#each all as p}<label class="opt"><input type="checkbox" checked={some.includes(p)} onchange={() => platform(p)} />{platformName(p)}</label>{/each}
      {/snippet}
    </Popover>
    {#if price}
      <Popover label={t("Precio")} value={[f.price || f.max === null ? priceName(f.price) : "", f.max !== null ? t("Hasta {price} $", { price: f.max }) : ""].filter(Boolean).join(" · ")} on={!!f.price || f.max !== null}>
        {#snippet children(close: () => void)}
          <div role="radiogroup" aria-label={t("Precio")}>
            {#each s.prices as p}<label class="opt"><input type="radio" name="itch-price" checked={f.price === p} onchange={() => itch.set({ price: p })} />{priceName(p)}</label>{/each}
          </div>
          <hr />
          <form onsubmit={(e) => (e.preventDefault(), close())}>
            <label class="max">{t("Precio máximo")}<span><input type="text" inputmode="decimal" value={f.max ?? ""} placeholder="—" onchange={limit} />$</span></label>
          </form>
          <p class="muted">{t("En dólares, que es lo que usa itch.io. Lo que esté en otra moneda sale igual, con su precio.")}</p>
        {/snippet}
      </Popover>
    {/if}
    {#if price}
      <Popover label={t("Nota")} value={f.min !== null ? minName(f.min) : ""} on={f.min !== null} width={270}>
        {#snippet children()}
          <div role="radiogroup" aria-label={t("Nota")}>
            <label class="opt"><input type="radio" name="itch-min" checked={f.min === null} onchange={() => itch.set({ min: null })} />{t("Cualquiera")}</label>
            {#each MIN as n}<label class="opt"><input type="radio" name="itch-min" checked={f.min === n} onchange={() => itch.set({ min: n })} /><Icon name="star" size={15} />{minName(n)}</label>{/each}
          </div>
          <p class="muted">{t("itch.io no filtra por nota: se mira juego a juego y tarda un poco. Los que nadie ha valorado no salen.")}</p>
        {/snippet}
      </Popover>
    {/if}
    {#if tags}
      <Popover label={t("Géneros")} value={f.tags.length ? (f.tags.length > 1 ? String(f.tags.length) : tagName(f.tags[0])) : ""} on={!!f.tags.length} width={340}>
        {#snippet children()}<Tags chosen={f.tags} onchange={(v) => itch.set({ tags: v })} />{/snippet}
      </Popover>
    {/if}
    {#if order}
      <Popover label={t("Orden")} value={orderName(f.order)} on={false} width={240}>
        {#snippet children()}
          <div role="radiogroup" aria-label={t("Orden")}>
            {#each s.orders as o}<label class="opt"><input type="radio" name="itch-order" checked={f.order === o} onchange={() => itch.set({ order: o })} />{orderName(o)}</label>{/each}
          </div>
        {/snippet}
      </Popover>
    {/if}
  </div>
  {#if chips.length}
    <div class="active" role="group" aria-label={t("Filtros puestos")}>
      {#each chips as c (c.name)}<button class="chip on" aria-label={t("Quitar {name}", { name: c.name })} onclick={c.off}>{c.name}<Icon name="close" size={14} /></button>{/each}
      <button class="btn small text" onclick={() => itch.clear()}>{t("Quitar filtros")}</button>
    </div>
  {/if}
{/if}

<style>
  .filters,
  .active {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .active {
    flex-basis: 100%;
  }
  .opt {
    display: flex;
    gap: 10px;
    align-items: center;
    min-height: 34px;
    padding: 0 6px;
    border-radius: 8px;
    font-size: 14px;
    cursor: pointer;
  }
  :global(html.pi) .opt:hover {
    background: var(--surface-container-highest);
  }
  .opt input {
    width: 17px;
    height: 17px;
    accent-color: var(--primary);
  }
  hr {
    margin: 8px 0;
    border: 0;
    border-top: 1px solid var(--outline-variant);
  }
  .max {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 6px;
    font-size: 14px;
  }
  .max input {
    width: 84px;
    height: 32px;
    margin-right: 6px;
    padding: 0 10px;
    border: 1px solid var(--outline-variant);
    border-radius: 10px;
    background: var(--surface-container);
    color: var(--on-surface);
    font: inherit;
    text-align: right;
  }
  p {
    margin: 8px 6px 0;
    font-size: 12.5px;
    line-height: 1.4;
  }
</style>
