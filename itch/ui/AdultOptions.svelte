<script lang="ts">
  import { t, tk, tn } from "../../src/lib/i18n.svelte";
  import { itch, type AdultMode } from "./itch.svelte";

  /** En Ajustes: qué hacer con los juegos para adultos. */
  const MODES: { id: AdultMode; label: string }[] = [
    { id: "hide", label: tk("Ocultar") },
    { id: "censor", label: tk("Tapar la portada") },
    { id: "show", label: tk("Mostrar") },
  ];
  const n = $derived(itch.adult.only.length);
</script>

<h3>{t("Juegos para adultos en itch.io")}</h3>
<div class="chips" role="group" aria-label={t("Juegos para adultos en itch.io")}>
  {#each MODES as m (m.id)}<button class="chip" class:on={itch.adult.mode === m.id} aria-pressed={itch.adult.mode === m.id} onclick={() => itch.setAdult(m.id)}>{t(m.label)}</button>{/each}
</div>
<p class="muted">
  {t("Los que su autor marca así o llevan una etiqueta como «Adult». Con la portada tapada, se pregunta al abrir cada uno.")}
  {#if n}{tn(n, "Has permitido ver {n} juego.", "Has permitido ver {n} juegos.")} <button class="btn small text" onclick={itch.forget}>{t("Volver a taparlos")}</button>{/if}
</p>

<style>
  h3 {
    margin: 20px 0 10px;
    font-size: 14px;
  }
  p {
    margin-top: 8px;
    font-size: 12px;
  }
</style>
