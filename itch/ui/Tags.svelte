<script lang="ts">
  import { t, tn } from "../../src/lib/i18n.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import { itch, plain, tagName } from "./itch.svelte";

  /** Todos los géneros y etiquetas de itch.io: son cientos, así que solo se
   *  pintan los que se ven. */
  let { chosen, onchange }: { chosen: string[]; onchange: (v: string[]) => void } = $props();
  const ROW = 36;
  const HIGH = 288;
  let text = $state("");
  let az = $state(localStorage.getItem("itch-tags-az") === "1");
  let top = $state(0);
  let at = $state(0);
  let list: HTMLDivElement;
  let input: HTMLInputElement;
  $effect(() => {
    requestAnimationFrame(() => input?.focus());
  });
  $effect(() => localStorage.setItem("itch-tags-az", az ? "1" : "0"));
  itch.loadTags();

  // Cada uno con su nombre traducido (si lo tiene) y el de itch.io, para buscar.
  const all = $derived(itch.tags.map((x) => ({ slug: x.slug, name: tagName(x.slug), find: plain(`${tagName(x.slug)} ${x.name} ${x.slug}`) })));
  const sorted = $derived(az ? [...all].sort((a, b) => a.name.localeCompare(b.name)) : all);
  const shown = $derived.by(() => {
    const q = plain(text);
    if (!q) return sorted;
    // Los que empiezan por lo escrito, delante.
    const hit = sorted.filter((x) => x.find.includes(q));
    return [...hit.filter((x) => x.find.startsWith(q)), ...hit.filter((x) => !x.find.startsWith(q))];
  });
  const from = $derived(Math.max(0, Math.floor(top / ROW) - 3));
  const rows = $derived(shown.slice(from, from + Math.ceil(HIGH / ROW) + 7));
  const back = () => {
    at = 0;
    if (list) list.scrollTop = 0;
  };
  // Una sola fila marcada: la del ratón o la de las flechas, la última que se
  // movió. Al desplazar la lista llegan avisos del ratón sin que se mueva.
  let mouse = "";
  function over(e: PointerEvent, n: number) {
    const now = `${e.screenX},${e.screenY}`;
    if (now !== mouse) at = n;
    mouse = now;
  }
  const toggle = (s: string) => onchange(chosen.includes(s) ? chosen.filter((x) => x !== s) : [...chosen, s]);
  // El foco se queda en el buscador: las flechas recorren la lista.
  function key(e: KeyboardEvent) {
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 7, PageUp: -7 }[e.key];
    if (step) {
      e.preventDefault();
      at = Math.max(0, Math.min(shown.length - 1, at + step));
      const y = at * ROW;
      if (y < list.scrollTop) list.scrollTop = y;
      else if (y + ROW > list.scrollTop + HIGH) list.scrollTop = y + ROW - HIGH;
    } else if (e.key === "Enter" && shown[at]) {
      e.preventDefault();
      toggle(shown[at].slug);
    }
  }
</script>

{#if chosen.length}
  <div class="chips">{#each chosen as s (s)}<button class="chip on" aria-label={t("Quitar {name}", { name: tagName(s) })} onclick={() => toggle(s)}>{tagName(s)}<Icon name="close" size={14} /></button>{/each}</div>
{/if}
<label class="find">
  <Icon name="search" size={16} />
  <input bind:this={input} bind:value={text} oninput={back} onkeydown={key} placeholder={t("Buscar un género…")} aria-label={t("Buscar un género")} role="combobox" aria-expanded="true" aria-controls="itch-tags" aria-activedescendant={shown[at] ? `tag-${shown[at].slug}` : undefined} autocomplete="off" spellcheck="false" />
</label>
<div class="top">
  <span class="muted">{tn(shown.length, "{n} género", "{n} géneros")}</span>
  <div role="group" aria-label={t("Ordenar")}>
    <button aria-pressed={!az} onclick={() => ((az = false), back())}>{t("Más usados")}</button>
    <button aria-pressed={az} onclick={() => ((az = true), back())}>{t("A-Z")}</button>
  </div>
</div>
<div class="list" id="itch-tags" role="listbox" aria-multiselectable="true" aria-label={t("Géneros")} tabindex="-1" bind:this={list} style="height:{Math.min(HIGH, Math.max(1, shown.length) * ROW)}px" onscroll={() => (top = list.scrollTop)}>
  <div style="height:{shown.length * ROW}px">
    {#each rows as x, i (x.slug)}
      {@const on = chosen.includes(x.slug)}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div class="row" class:on class:at={from + i === at} id="tag-{x.slug}" role="option" tabindex="-1" aria-selected={on} aria-setsize={shown.length} aria-posinset={from + i + 1} style="top:{(from + i) * ROW}px" onpointermove={(e) => over(e, from + i)} onclick={() => ((at = from + i), toggle(x.slug))}>
        <span>{x.name}</span>{#if on}<Icon name="check" size={16} />{/if}
      </div>
    {/each}
  </div>
  {#if !shown.length}<p class="muted none">{t("Ningún género se llama así.")}</p>{/if}
</div>

<style>
  .chips {
    max-height: 84px;
    margin-bottom: 10px;
    overflow-y: auto;
  }
  .find {
    display: flex;
    gap: 8px;
    align-items: center;
    height: 36px;
    padding: 0 12px;
    border-radius: 10px;
    background: var(--surface-container);
    color: var(--on-surface-variant);
  }
  .find:focus-within {
    outline: 2px solid var(--primary);
  }
  input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: none;
    color: var(--on-surface);
    font: inherit;
    font-size: 14px;
  }
  .top {
    display: flex;
    gap: 8px;
    align-items: center;
    justify-content: space-between;
    margin: 8px 0 6px;
    font-size: 13px;
  }
  .top button {
    padding: 4px 10px;
    border-radius: 8px;
    font-size: 13px;
    font-weight: 500;
    color: var(--on-surface-variant);
  }
  .top button[aria-pressed="true"] {
    background: var(--selected);
    color: var(--on-selected);
  }
  .list {
    position: relative;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .row {
    position: absolute;
    left: 0;
    right: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 36px;
    padding: 0 12px;
    border-radius: 8px;
    font-size: 14px;
    cursor: pointer;
  }
  .row span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row.at {
    background: var(--surface-container-highest);
  }
  .row.on {
    color: var(--primary-text);
    font-weight: 600;
  }
  .none {
    position: absolute;
    inset: 6px 12px auto;
    font-size: 13px;
  }
</style>
