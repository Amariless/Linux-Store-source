<script lang="ts">
  // El README como texto: cada trozo se pinta con su etiqueta, nunca como HTML.
  import { mediaUrl, type GhBlock, type GhLink, type GhSpan } from "../lib/api";
  import Icon from "./Icon.svelte";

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
  const isFile = (l: GhLink) => l.kind !== "web";
</script>

{#snippet inner(s: GhSpan)}
  {#if s.img}<img src={mediaUrl(s.img)} alt={s.text} style={s.width ? `width:${s.width}px` : ""} loading="lazy" decoding="async" draggable="false" />
  {:else if s.code}<code>{s.text}</code>
  {:else if s.bold}<strong>{s.text}</strong>
  {:else}{s.text}{/if}
{/snippet}

{#snippet line(spans: GhSpan[])}
  {#each spans as s}{#if s.link}<button class="a" class:file={isFile(s.link)} title={s.link.url} onclick={() => s.link && onlink(s.link)}>{#if isFile(s.link) && !s.img}<Icon name="download" size={13} />{/if}{@render inner(s)}</button>{:else}{@render inner(s)}{/if}{/each}
{/snippet}

<div class="readme selectable">
  {#each shown as b}
    {#if b.t === "h"}
      <svelte:element this={b.level <= 1 ? "h3" : b.level === 2 ? "h4" : "h5"}>{@render line(b.spans)}</svelte:element>
    {:else if b.t === "code"}
      <pre>{b.spans.map((s) => s.text).join("")}</pre>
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
      <p class={b.t} style={b.t === "li" ? `--l:${b.level}` : ""}>{@render line(b.spans)}</p>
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
  p {
    max-width: 78ch;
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
    background: var(--surface-container-low);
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
    background: var(--surface-container-low);
    line-height: 1.5;
    overflow-wrap: normal;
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
