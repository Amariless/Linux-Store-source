<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { api } from "../lib/api";
  import { isFlatpak, isNative, SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { target }: { target: NonNullable<typeof store.removeTarget> } = $props();
  let error = $state<string | null>(null);
  let busy = $state(false);
  const close = () => (store.removeTarget = null);

  async function go() {
    busy = true;
    try {
      await api.remove(target.source, target.id, target.scope);
      close();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal onclose={close} width={460}>
  <div class="ico"><Icon name="trash" size={26} /></div>
  <h2>{t("¿Desinstalar {name}?", { name: target.name })}</h2>
  <p class="muted">
    {t("Se quitará de {source}.", { source: SOURCE_SHORT[target.source] + (target.scope ? ` (${target.scope === "user" ? t("usuario") : t("sistema")})` : "") })}
    {#if isNative(target.source)}{t("También se quitarán las dependencias que ya no use ningún otro paquete.")}{:else if isFlatpak(target.source)}{t("También se quitarán los componentes de Flatpak que ya no use ninguna app. Tus datos se quedan.")}{:else if target.source === "snap"}{t("snap guarda una copia de sus datos durante 31 días.")}{/if}
  </p>
  {#if error}<p class="err selectable">{error}</p>{/if}
  <div class="buttons">
    <button class="btn text" onclick={close}>{t("Cancelar")}</button>
    <button class="btn danger" disabled={busy} onclick={go}>{t("Desinstalar")}</button>
  </div>
</Modal>

<style>
  .ico {
    width: 52px;
    height: 52px;
    border-radius: 16px;
    display: grid;
    place-items: center;
    background: var(--error-container);
    color: var(--on-error-container);
    margin-bottom: 14px;
  }
  h2 {
    font-size: 20px;
    margin-bottom: 8px;
  }
  .err {
    margin-top: 10px;
    color: var(--error);
    white-space: pre-wrap;
  }
  .buttons {
    display: flex;
    justify-content: end;
    gap: 8px;
    margin-top: 20px;
  }
</style>
