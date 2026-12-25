<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import { itch } from "./itch.svelte";

  /** Antes de enseñar algo para adultos se pregunta qué hacer: al abrir un juego
   *  (`game`) o al pedir esa clase de juegos. */
  let { game = null, onback }: { game?: { url: string; title: string } | null; onback?: () => void } = $props();
  function hide() {
    itch.setAdult("hide");
    onback?.();
  }
</script>

<section class="card ask" aria-labelledby="adult-h">
  <Icon name="hidden" size={34} />
  <h1 id="adult-h">{game ? t("«{name}» es para adultos", { name: game.title }) : t("Juegos para adultos")}</h1>
  <p class="muted">
    {itch.adult.mode === "hide" ? t("Ahora están ocultos.") : t("Ahora salen con la portada tapada.")}
    {t("Son solo para mayores de edad. ¿Cómo quieres verlos? Se cambia cuando quieras en Ajustes.")}
  </p>
  <div class="acts">
    {#if game}
      <button class="btn filled" onclick={() => game && itch.allow(game.url)}>{t("Mostrar solo este juego")}</button>
      <button class="btn tonal" onclick={() => itch.setAdult("show")}>{t("Mostrarlos todos")}</button>
    {:else}
      <button class="btn filled" onclick={() => itch.setAdult("censor")}>{t("Con la portada tapada")}</button>
      <button class="btn tonal" onclick={() => itch.setAdult("show")}>{t("Mostrarlos todos")}</button>
    {/if}
    {#if itch.adult.mode !== "hide"}<button class="btn tonal" onclick={hide}>{t("Ocultarlos")}</button>{/if}
    {#if onback}<button class="btn text" onclick={onback}>{t("Volver")}</button>{/if}
  </div>
</section>

<style>
  .ask {
    display: grid;
    gap: 12px;
    justify-items: center;
    max-width: 640px;
    margin: 40px auto;
    padding: 36px 32px;
    text-align: center;
  }
  h1 {
    font-size: 22px;
    font-weight: 650;
    overflow-wrap: anywhere;
  }
  p {
    max-width: 48ch;
    line-height: 1.5;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    justify-content: center;
    margin-top: 8px;
  }
</style>
