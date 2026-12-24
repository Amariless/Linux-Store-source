<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import { store } from "../../src/lib/store.svelte";
  import { cf, cfApi, problem } from "./curseforge.svelte";

  /** CurseForge en Ajustes: apagada hasta que se pone una clave propia. */
  let key = $state("");
  let busy = $state(false);
  let error = $state("");
  let changing = $state(false);
  const on = $derived(store.curseforge);
  cf.loadStatus().catch((e) => (error = problem(e).text));

  async function act(f: () => Promise<void>) {
    busy = true;
    error = "";
    try {
      await f();
      await cf.loadStatus();
    } catch (e) {
      error = problem(e).text;
    }
    busy = false;
  }
  const activate = () =>
    act(async () => {
      if (key.trim() || !cf.status?.key) await cfApi.setKey(key);
      key = "";
      changing = false;
      cf.games = null;
      await store.setCurseforge(true);
    });
  const off = () => act(() => store.setCurseforge(false));
  const forget = () =>
    act(async () => {
      await store.setCurseforge(false);
      await cfApi.forgetKey();
    });
  const asking = $derived(changing || !cf.status?.key);
</script>

<div class="src card">
  <div class="shead">
    <span class="label">CurseForge</span>
    <span class="badge">{t("Provisional")}</span>
    <span class="muted small">{on ? t("Activada") : t("Apagada")}</span>
  </div>
  <p class="muted small">{t("Mods y añadidos para juegos. Viene apagada, y así no usa internet. Para activarla hace falta una clave de la API de CurseForge a tu nombre: se pide en su web, la revisan ellos y no se puede compartir.")}</p>
  {#if asking}
    <form onsubmit={(e) => (e.preventDefault(), activate())}>
      <input type="password" bind:value={key} placeholder={t("Tu clave de la API")} aria-label={t("Tu clave de la API")} autocomplete="off" spellcheck="false" />
      <button class="btn small tonal" disabled={busy || !key.trim()}>{busy ? t("Comprobando…") : t("Activar")}</button>
      {#if changing}<button type="button" class="btn small text" onclick={() => ((changing = false), (key = ""))}>{t("Cancelar")}</button>{/if}
    </form>
    <p class="muted small">{t("Se guarda en este equipo, en un archivo que solo puede leer tu usuario, y solo se envía a CurseForge. Al activarla aceptas sus condiciones.")}</p>
  {:else}
    <div class="acts">
      {#if on}<button class="btn small tonal" disabled={busy} onclick={off}>{t("Apagar")}</button>{:else}<button class="btn small tonal" disabled={busy} onclick={activate}>{t("Activar")}</button>{/if}
      <button class="btn small text" disabled={busy} onclick={() => (changing = true)}>{t("Cambiar la clave")}</button>
      <button class="btn small text" disabled={busy} onclick={forget}>{t("Borrar la clave")}</button>
    </div>
  {/if}
  {#if error}<p class="bad small" role="alert">{error}</p>{/if}
  {#if cf.status}
    <div class="acts">
      <button class="btn small text" onclick={() => store.openLink(cf.status!.key_page)}>{t("Pedir una clave")}</button>
      <button class="btn small text" onclick={() => store.openLink(cf.status!.terms_page)}>{t("Condiciones de CurseForge")}</button>
    </div>
  {/if}
</div>

<style>
  .src {
    display: grid;
    gap: 6px;
    padding: 12px 14px;
    background: var(--surface-container);
  }
  .shead {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .label {
    flex: 1;
    font-weight: 500;
  }
  .small {
    font-size: 12px;
  }
  form,
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
  }
  input {
    flex: 1 1 200px;
    height: 34px;
    padding: 0 12px;
    border: 1px solid var(--outline-variant);
    border-radius: 10px;
    background: var(--surface-container-low);
    color: var(--on-surface);
    font: inherit;
    font-size: 13px;
  }
  .bad {
    color: var(--error);
  }
</style>
