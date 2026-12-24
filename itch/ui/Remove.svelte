<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import { bytes } from "../../src/lib/format";
  import Icon from "../../src/components/Icon.svelte";
  import Modal from "../../src/components/Modal.svelte";
  import { itch, itchApi, problem, type Game } from "./itch.svelte";

  let { game }: { game: Game } = $props();
  let data = $state(false);
  let busy = $state(false);
  let error = $state("");
  const close = () => (itch.removing = null);
  async function go() {
    busy = true;
    try {
      await itchApi.remove(game.id, data);
      close();
    } catch (e) {
      error = problem(e).text;
    }
    busy = false;
  }
</script>

<Modal onclose={close} width={460}>
  <div class="ico"><Icon name="trash" size={26} /></div>
  <h2>{t("¿Desinstalar {name}?", { name: game.title })}</h2>
  <p class="muted">{t("Se borra la carpeta del juego ({size}). Si guardaba partidas dentro de ella, se borran también.", { size: bytes(game.size) })}</p>
  {#if game.data}
    <label><input type="checkbox" bind:checked={data} />{t("Borrar también sus partidas y ajustes ({size})", { size: bytes(game.data) })}</label>
  {/if}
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
    overflow-wrap: anywhere;
  }
  label {
    display: flex;
    gap: 10px;
    align-items: center;
    margin-top: 14px;
    font-size: 13.5px;
  }
  input {
    width: 18px;
    height: 18px;
    margin: 0;
    accent-color: var(--primary);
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
