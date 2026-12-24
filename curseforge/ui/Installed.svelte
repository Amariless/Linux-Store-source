<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import { bytes } from "../../src/lib/format";
  import { store } from "../../src/lib/store.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import Modal from "../../src/components/Modal.svelte";
  import { cf, cfApi, fileName, folderOf, problem, type Installed } from "./curseforge.svelte";

  /** Lo descargado de CurseForge, en la pestaña Instaladas. Funciona también con
   *  la tienda apagada y sin internet. */
  let { items }: { items: Installed[] } = $props();
  let busy = $state(false);
  let error = $state("");
  const name = (i: Installed) => cf.names[i.project] ?? fileName(i.path);
  const folder = (i: Installed) => cfApi.folder(i.path).catch((e) => store.showToast(problem(e).text, "error"));
  function open(i: Installed) {
    if (!store.curseforge) return;
    cf.project = i.project;
    store.tab = "curseforge";
  }
  async function remove() {
    const i = cf.removing!;
    busy = true;
    error = "";
    try {
      const gone = await cfApi.remove(i.path);
      cf.removing = null;
      store.showToast(gone ? t("{name}: quitado", { name: fileName(i.path) }) : t("{name} ya no sale en la lista. El archivo no se ha tocado.", { name: fileName(i.path) }));
    } catch (e) {
      error = problem(e).text;
    }
    busy = false;
  }
</script>

<div class="list">
  {#each items as i (i.path)}
    <div class="row card">
      <button class="main" disabled={!store.curseforge} onclick={() => open(i)}>
        <span class="ico"><Icon name="box" size={22} /></span>
        <span class="meta"><span class="name">{name(i)}</span><span class="muted small" title={i.path}>{cf.names[i.project] ? `${fileName(i.path)} · ` : ""}{folderOf(i.path)}</span></span>
      </button>
      {#if cf.updates.some((u) => u.path === i.path)}<button class="upd" title={t("Hay una versión nueva: ver actualizaciones")} onclick={() => (store.tab = "updates")}><Icon name="download" size={14} />{t("Actualización")}</button>{/if}
      {#if i.state === "changed"}<span class="badge" title={t("Ha cambiado desde que lo puso Linux Store: no se actualiza ni se borra.")}>{t("Modificado")}</span>{:else if i.state === "missing"}<span class="badge">{t("Ya no está")}</span>{/if}
      <span class="badge">CurseForge</span>
      <span class="muted small size">{bytes(i.size)}</span>
      <button class="btn small tonal" title={t("Abrir la carpeta de {name}", { name: fileName(i.path) })} onclick={() => folder(i)}>{t("Abrir la carpeta")}</button>
      <button class="icon-btn remove" title={t("Quitar {name}", { name: fileName(i.path) })} aria-label={t("Quitar {name}", { name: fileName(i.path) })} onclick={() => ((error = ""), (cf.removing = i))}><Icon name="trash" size={18} /></button>
    </div>
  {/each}
</div>

{#if cf.removing}
  {@const i = cf.removing}
  <Modal onclose={() => (cf.removing = null)} width={460}>
    <h2>{t("¿Quitar {name}?", { name: fileName(i.path) })}</h2>
    <p class="muted selectable">{i.path}</p>
    <p class="muted">{i.state === "ok" ? t("El archivo va a la papelera. Las partidas que lo usaban pueden dejar de abrirse bien.") : i.state === "changed" ? t("El archivo ha cambiado desde que lo puso Linux Store, así que se queda donde está. Solo dejará de salir en esta lista.") : t("El archivo ya no está. Solo dejará de salir en esta lista.")}</p>
    {#if error}<p class="err selectable" role="alert">{error}</p>{/if}
    <div class="buttons">
      <button class="btn text" onclick={() => (cf.removing = null)}>{t("Cancelar")}</button>
      <button class="btn danger" disabled={busy} onclick={remove}>{t("Quitar")}</button>
    </div>
  </Modal>
{/if}

<style>
  .list {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
  }
  .row {
    display: flex;
    gap: 12px;
    align-items: center;
    padding: 8px 14px 8px 8px;
  }
  .main {
    display: flex;
    flex: 1;
    gap: 12px;
    align-items: center;
    min-width: 0;
    padding: 4px;
    border-radius: 12px;
    text-align: left;
  }
  .main:disabled {
    opacity: 1;
    cursor: default;
  }
  .ico {
    display: grid;
    flex: none;
    place-items: center;
    width: 44px;
    height: 44px;
    border-radius: 12px;
    background: var(--surface-container-high);
  }
  .meta {
    display: grid;
    min-width: 0;
  }
  .name {
    font-weight: 600;
  }
  .name,
  .small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .small {
    font-size: 12px;
  }
  .size {
    width: 64px;
    text-align: right;
  }
  .upd {
    display: inline-flex;
    gap: 4px;
    align-items: center;
    height: 24px;
    padding: 0 8px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    background: var(--primary-container);
    color: var(--on-primary-container);
  }
  .icon-btn {
    width: 34px;
    height: 34px;
  }
  :global(html.pi) .remove:hover {
    background: var(--error-container);
    color: var(--on-error-container);
  }
  h2 {
    margin-bottom: 8px;
    font-size: 20px;
    overflow-wrap: anywhere;
  }
  p {
    margin-top: 6px;
    overflow-wrap: anywhere;
  }
  .err {
    color: var(--error);
  }
  .buttons {
    display: flex;
    justify-content: end;
    gap: 8px;
    margin-top: 20px;
  }
</style>
