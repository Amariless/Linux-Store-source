<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import { bytes, date } from "../../src/lib/format";
  import { store } from "../../src/lib/store.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import Modal from "../../src/components/Modal.svelte";
  import { cf, cfApi, problem, type File, type Page } from "./curseforge.svelte";

  let { page, file }: { page: Page; file: File } = $props();
  const known = $derived([...new Set([page.folder, page.last].filter((f): f is string => !!f))]);
  // svelte-ignore state_referenced_locally
  let folder = $state<string | null>(page.last ?? page.folder);
  let picked = $state<string | null>(null);
  let busy = $state(false);
  let error = $state("");
  const close = () => (cf.installing = null);
  const short = (p: string) => p.replace(/^\/home\/[^/]+/, "~");

  async function pick() {
    error = "";
    try {
      const p = await cfApi.pickFolder(folder);
      if (p) picked = folder = p;
    } catch (e) {
      error = problem(e).text;
    }
  }
  async function go() {
    if (!folder) return;
    busy = true;
    error = "";
    try {
      await cfApi.install(page.project.id, file.id, page.project.name, folder);
      close();
    } catch (e) {
      error = problem(e).text;
    }
    busy = false;
  }
</script>

<Modal onclose={close} width={520}>
  <h2>{t("Descargar {name}", { name: page.project.name })}</h2>
  <dl class="selectable">
    <dt>{t("Archivo")}</dt><dd>{file.file}</dd>
    <dt>{t("Origen")}</dt><dd>CurseForge · {page.project.author}</dd>
    {#if file.versions.length}<dt>{t("Para")}</dt><dd>{file.versions.slice(0, 12).join(", ")}</dd>{/if}
    <dt>{t("Tamaño")}</dt><dd>{bytes(file.size)}{file.date ? ` · ${date(file.date)}` : ""}</dd>
    <dt>{t("Firma")}</dt><dd>{t("Ninguna. Se comprueba la suma SHA-1 que da CurseForge.")}</dd>
  </dl>
  {#if page.needs.length}<p class="note"><Icon name="info" size={16} />{t("Para funcionar necesita también: {list}. No se descargan solos.", { list: page.needs.map((n) => n.name).join(", ") })}</p>{/if}

  <h3 id="where">{t("Dónde guardarlo")}</h3>
  <div class="places" role="radiogroup" aria-labelledby="where">
    {#each known as f (f)}
      <label><input type="radio" name="folder" value={f} bind:group={folder} /><span><span class="selectable">{short(f)}</span><span class="muted">{f === page.folder ? t("La carpeta del juego") : t("La última que usaste")}</span></span></label>
    {/each}
    {#if picked && !known.includes(picked)}<label><input type="radio" name="folder" value={picked} bind:group={folder} /><span class="selectable">{short(picked)}</span></label>{/if}
  </div>
  <button class="btn small text" onclick={pick}><Icon name="external" size={16} />{t("Elegir otra carpeta…")}</button>
  <p class="muted small">{t("Nunca se cambia ni se borra un archivo que no haya puesto Linux Store. Los .zip se guardan sin descomprimir.")}</p>
  {#if error}<p class="err selectable" role="alert">{error}</p>{/if}
  <div class="buttons">
    <button class="btn text" onclick={close}>{t("Cancelar")}</button>
    <button class="btn filled" disabled={!folder || busy} onclick={go}><Icon name="download" />{t("Descargar")}</button>
  </div>
</Modal>

<style>
  h2 {
    font-size: 20px;
    margin-bottom: 12px;
    overflow-wrap: anywhere;
  }
  h3 {
    margin: 18px 0 8px;
    font-size: 14px;
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 6px 16px;
    margin: 0;
    font-size: 13.5px;
  }
  dt {
    color: var(--on-surface-variant);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .note {
    display: flex;
    gap: 8px;
    margin-top: 14px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--surface-container-high);
    font-size: 13px;
    line-height: 1.45;
  }
  .note :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .places {
    display: grid;
    gap: 6px;
    font-size: 13.5px;
  }
  .places label {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .places label > span {
    display: grid;
    overflow-wrap: anywhere;
  }
  .places .muted,
  .small {
    font-size: 12px;
  }
  .places input {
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
    margin-top: 18px;
  }
</style>
