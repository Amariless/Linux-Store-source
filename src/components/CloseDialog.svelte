<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { api } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import Modal from "./Modal.svelte";

  // Se ha pedido cerrar la tienda con algo en marcha: cortarlo podría dejar un
  // programa a medias.
  const close = () => (store.closing = false);
  const left = $derived(Object.values(store.jobs).filter((j) => j.state === "running" || j.state === "queued"));
  // Ha acabado mientras se pensaba.
  let any = false;
  $effect(() => {
    if (left.length) any = true;
    else if (any) close();
  });
  async function later() {
    close();
    try {
      await api.closeLater();
    } catch (e) {
      store.showToast(String(e), "error");
    }
  }
</script>

<Modal onclose={close} width={460}>
  <h2>{t("Aún hay algo en marcha")}</h2>
  {#if left.length}<p><strong>{left.map((j) => j.name).join(", ")}</strong></p>{/if}
  <p class="muted">{t("Cortarlo ahora podría dejarlo a medias. La ventana se puede quitar ya: Linux Store se cierra sola al terminar y, si algo falla, vuelve a salir.")}</p>
  <div class="buttons">
    <button class="btn text" onclick={close}>{t("Seguir aquí")}</button>
    <button class="btn filled" onclick={later}>{t("Cerrar al terminar")}</button>
  </div>
</Modal>

<style>
  h2 {
    font-size: 20px;
    margin-bottom: 8px;
  }
  p {
    margin: 0 0 10px;
    overflow-wrap: anywhere;
  }
  .buttons {
    display: flex;
    justify-content: end;
    gap: 8px;
    margin-top: 20px;
  }
</style>
