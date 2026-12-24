<script lang="ts">
  import type { Snippet } from "svelte";
  import type { Trust } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";

  /** De quién viene lo que se instala y si alguien lo comprueba: lo primero
   *  que hay que saber de una app, así que va arriba y no en un detalle. */
  let { trust, extra = null, children }: { trust: Trust; extra?: string | null; children?: Snippet } = $props();
</script>

<section class="trust {trust.level}" aria-label={t("Confianza")}>
  <span class="mark"><Icon name={trust.level === "ok" ? "shield" : "warn"} size={22} />{#if trust.level === "ok"}<span class="tick"><Icon name="check" size={12} stroke={3} /></span>{/if}</span>
  <div class="selectable">
    <h2>{trust.title}</h2>
    <p>{trust.text}{#if extra}{" "}<strong>{extra}</strong>{/if}</p>
    {#each trust.keys as k}<p class="key">{k}</p>{/each}
  </div>
  {#if children}<div class="more">{@render children()}</div>{/if}
</section>

<style>
  .trust {
    display: flex;
    gap: 14px;
    align-items: center;
    margin-top: 22px;
    padding: 13px 18px;
    border-radius: var(--radius-m);
    background: color-mix(in srgb, var(--secondary) 15%, var(--surface-container-low));
  }
  .trust.warn {
    background: color-mix(in srgb, var(--tertiary) 16%, var(--surface-container-low));
  }
  .trust.bad {
    background: var(--error-container);
    color: var(--on-error-container);
  }
  .mark {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    width: 42px;
    height: 42px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--secondary) 24%, transparent);
    color: var(--secondary-text);
  }
  .warn .mark {
    background: color-mix(in srgb, var(--tertiary) 24%, transparent);
    color: var(--on-surface);
  }
  .bad .mark {
    background: none;
    color: inherit;
  }
  .tick {
    position: absolute;
    display: grid;
  }
  .trust > div:not(.more) {
    flex: 1;
    min-width: 0;
  }
  h2 {
    font-size: 15px;
    font-weight: 600;
  }
  p {
    margin-top: 2px;
    max-width: 78ch;
    font-size: 13px;
    line-height: 1.45;
    color: var(--on-surface-variant);
  }
  .bad p {
    color: inherit;
  }
  strong {
    font-weight: 600;
    color: var(--on-surface);
  }
  .key {
    font-family: monospace;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .more {
    flex: none;
  }
</style>
