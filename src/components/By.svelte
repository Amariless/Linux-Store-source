<script lang="ts">
  import { t } from "../lib/i18n.svelte";

  /** De quién es, en una ficha. Al pulsarlo se ve lo demás que tiene en esa
   *  tienda. Sin `onclick` no hay nada más que enseñar. */
  let { name, plain = false, onclick }: { name: string; plain?: boolean; onclick?: () => void } = $props();
  const text = $derived(plain ? name : t("de {owner}", { owner: name }));
</script>

{#if onclick}<button class="by" title={t("Ver lo demás de {name}", { name })} {onclick}>{text}</button>{:else}<span class="muted selectable">{text}</span>{/if}

<style>
  .by {
    max-width: 100%;
    padding: 0;
    overflow-wrap: anywhere;
    text-align: left;
    color: var(--primary-text);
  }
  .by:hover {
    text-decoration: underline;
  }
</style>
