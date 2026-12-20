<script lang="ts">
  // El README como texto: cada trozo se pinta con su etiqueta, nunca como HTML.
  import { mediaUrl, type GhBlock, type GhLink, type GhSpan, type Shot } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";
  import Lightbox from "./Lightbox.svelte";

  let { blocks, onlink }: { blocks: GhBlock[]; onlink: (l: GhLink) => void } = $props();
  const FIRST = 60;
  let all = $state(false);
  const shown = $derived(all ? blocks : blocks.slice(0, FIRST));
  // Lo primero, ya; el resto, cuando el motor respire.
  $effect(() => {
    blocks;
    all = false;
    const timer = setTimeout(() => (all = true), 400);
    return () => clearTimeout(timer);
  });
  // ---------- Imágenes en grande ----------
  let root: HTMLDivElement;
  /** Medida real de cada imagen, al cargar. Las insignias no se amplían. */
  let sizes = $state<Record<string, { w: number; h: number }>>({});
  const big = (u: string) => (sizes[u]?.w ?? 0) >= 200 && (sizes[u]?.h ?? 0) >= 80;
  function measured(u: string, e: Event) {
    const i = e.currentTarget as HTMLImageElement;
    sizes[u] = { w: i.naturalWidth, h: i.naturalHeight };
  }
  let open = $state.raw<{ shots: Shot[]; start: number } | null>(null);
  function zoom(u: string) {
    const all = [...new Set([...root.querySelectorAll<HTMLElement>("[data-zoom]")].map((e) => e.dataset.zoom!))];
    open = { shots: all.map((x) => ({ thumb: x, full: x, ...sizes[x] })), start: Math.max(0, all.indexOf(u)) };
  }

  // ---------- Copiar código ----------
  let copied = $state(-1);
  let timer: ReturnType<typeof setTimeout> | undefined;
  async function copy(i: number, text: string) {
    try {
      await navigator.clipboard.writeText(text.replace(/\n$/, ""));
      copied = i;
      clearTimeout(timer);
      timer = setTimeout(() => (copied = -1), 1800);
    } catch {
      store.showToast(t("No se pudo copiar."), "error");
    }
  }

  const isFile = (l: GhLink) => l.kind !== "web";
</script>

{#snippet inner(s: GhSpan)}
  {#if s.img}<img src={mediaUrl(s.img)} alt={s.text} style={s.width ? `width:${s.width}px` : ""} loading="lazy" decoding="async" draggable="false" onload={(e) => s.img && measured(s.img, e)} />
  {:else if s.code}<code>{s.text}</code>
  {:else if s.bold}<strong>{s.text}</strong>
  {:else}{s.text}{/if}
{/snippet}

{#snippet line(spans: GhSpan[])}
  {#each spans as s}{#if s.link}<button class="a" class:file={isFile(s.link)} title={s.link.url} onclick={() => s.link && onlink(s.link)}>{#if isFile(s.link) && !s.img}<Icon name="download" size={13} />{/if}{@render inner(s)}</button>{:else if s.img && big(s.img)}<button class="zoom" data-zoom={s.img} title={t("Ver en grande")} aria-label="{t('Ver en grande')}{s.text ? `: ${s.text}` : ''}" onclick={() => s.img && zoom(s.img)}>{@render inner(s)}</button>{:else}{@render inner(s)}{/if}{/each}
{/snippet}

{#if open}<Lightbox shots={open.shots} start={open.start} natural onclose={() => (open = null)} />{/if}

<div class="readme selectable" bind:this={root}>
  {#each shown as b, i}
    {#if b.t === "h"}
      <svelte:element this={b.level <= 1 ? "h3" : b.level === 2 ? "h4" : "h5"} class={b.center ? "center" : undefined}>{@render line(b.spans)}</svelte:element>
    {:else if b.t === "code"}
      {@const code = b.spans.map((s) => s.text).join("")}
      <div class="code">
        <pre>{code}</pre>
        <button class="copy" class:done={copied === i} title={t("Copiar")} aria-label={t("Copiar")} onclick={() => copy(i, code)}><Icon name={copied === i ? "check" : "copy"} size={16} />{#if copied === i}<span role="status">{t("Copiado")}</span>{/if}</button>
      </div>
    {:else if b.t === "table"}
      <div class="wide">
        <table>
          <tbody>
            {#each b.rows ?? [] as r}<tr>{#each r as c}<td>{@render line(c)}</td>{/each}</tr>{/each}
          </tbody>
        </table>
      </div>
    {:else if b.t === "hr"}
      <hr />
    {:else}
      <p class={b.center ? `${b.t} center` : b.t} style={b.t === "li" ? `--l:${b.level}` : ""}>{@render line(b.spans)}</p>
    {/if}
  {/each}
</div>

<style>
  .readme {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
    font-size: 14px;
    line-height: 1.6;
    overflow-wrap: anywhere;
  }
  h3,
  h4,
  h5 {
    margin: 12px 0 0;
    font-weight: 600;
    line-height: 1.3;
  }
  h3 {
    font-size: 20px;
  }
  h4 {
    font-size: 17px;
  }
  h5 {
    font-size: 15px;
  }
  .center {
    text-align: center;
  }
  p {
    white-space: pre-line;
  }
  .li {
    position: relative;
    margin-top: -6px;
    padding-left: calc(var(--l) * 18px);
  }
  .li::before {
    content: "";
    position: absolute;
    left: calc(var(--l) * 18px - 13px);
    top: 0.7em;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--outline);
  }
  .quote {
    padding: 10px 14px;
    border-radius: var(--radius-s);
    background: var(--surface-container);
    color: var(--on-surface-variant);
  }
  .wide {
    overflow-x: auto;
  }
  table {
    border-collapse: collapse;
    font-size: 13px;
  }
  td {
    padding: 7px 12px;
    vertical-align: top;
    white-space: pre-line;
    border-bottom: 1px solid var(--outline-variant);
  }
  tr:first-child td {
    font-weight: 600;
  }
  pre {
    margin: 0;
    padding: 12px 14px;
    overflow-x: auto;
    border-radius: var(--radius-s);
    background: var(--surface-container-high);
    line-height: 1.5;
    overflow-wrap: normal;
  }
  .code {
    position: relative;
  }
  /* Aparece al pasar el ratón o al llegar con el teclado. */
  .copy {
    position: absolute;
    top: 6px;
    right: 6px;
    display: inline-flex;
    gap: 6px;
    align-items: center;
    height: 30px;
    padding: 0 8px;
    border-radius: 8px;
    border: 1px solid var(--outline-variant);
    background: var(--surface-container-high);
    color: var(--on-surface);
    font-size: 12px;
    opacity: 0;
    transition: opacity var(--t-fast) var(--ease);
  }
  .code:hover .copy,
  .copy:focus-visible,
  .copy.done {
    opacity: 1;
  }
  .zoom {
    display: inline;
    padding: 0;
    max-width: 100%;
    cursor: zoom-in;
  }
  pre,
  code {
    font-family: "JetBrains Mono", ui-monospace, monospace;
    font-size: 12.5px;
  }
  code {
    padding: 1px 5px;
    border-radius: 5px;
    background: var(--surface-container);
  }
  hr {
    width: 100%;
    margin: 6px 0;
    border: 0;
    border-top: 1px solid var(--outline-variant);
  }
  img {
    max-width: 100%;
    max-height: 360px;
    object-fit: contain;
    vertical-align: middle;
    border-radius: 6px;
  }
  .a {
    display: inline;
    padding: 0;
    color: var(--primary-text);
    text-align: inherit;
    text-decoration: underline;
    text-decoration-color: color-mix(in srgb, currentColor 40%, transparent);
    text-underline-offset: 3px;
    user-select: text;
    -webkit-user-select: text;
  }
  .a.file {
    font-weight: 600;
  }
  .a :global(svg) {
    margin-right: 4px;
    vertical-align: -2px;
  }
</style>
