<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";

  /** Vuelve a pedir lo que se está viendo, sin vaciarlo mientras tanto. `run`
   *  termina cuando ya ha llegado; `busy`: se está pidiendo por otro lado. */
  let { run, busy = false }: { run: () => Promise<unknown>; busy?: boolean } = $props();
  let going = $state(false);
  let done = $state(false);
  const on = $derived(going || busy);

  async function go() {
    if (on) return;
    going = true;
    done = false;
    // Aunque conteste al momento, que se vea que se ha hecho.
    const least = new Promise((r) => setTimeout(r, 600));
    try {
      await run();
      done = true;
    } catch (e) {
      store.showToast(String(e), "error");
    }
    await least;
    going = false;
  }
</script>

<!-- aria-disabled y no disabled: si no, se perdería el foco del teclado. -->
<button class="icon-btn refresh" class:on aria-disabled={on} aria-busy={on} title={on ? t("Refrescando…") : t("Refrescar")} aria-label={t("Refrescar")} onclick={go}>
  <span class:spinning={on}><Icon name="refresh" size={18} /></span>
</button>
<span class="sr-only" role="status">{going ? t("Refrescando…") : done ? t("Lista refrescada") : ""}</span>

<style>
  .refresh {
    flex: none;
    width: 36px;
    height: 36px;
    background: var(--surface-container);
  }
  .refresh.on {
    color: var(--primary-text);
    cursor: progress;
  }
  .refresh span {
    display: grid;
    place-items: center;
  }
  .spinning {
    animation: spin 900ms linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
