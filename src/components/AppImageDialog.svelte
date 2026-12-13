<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { api, type AppImageInfo } from "../lib/api";
  import { bytes } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import AppIcon from "./AppIcon.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { path }: { path: string } = $props();
  let info = $state<AppImageInfo | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  /** Lanzador creado (ya instalada). */
  let done = $state<string | null>(null);
  let replace = $state(true);
  const close = () => (store.localFile = null);

  $effect(() => {
    const p = path;
    info = null;
    error = null;
    done = null;
    api.inspectAppImage(p).then(
      (i) => {
        if (p === path) {
          info = i;
          done = i.installed_as;
        }
      },
      (e) => (error = String(e)),
    );
  });

  const home = (p: string) => p.replace(/^\/home\/[^/]+/, "~");
  const moving = $derived(!!info && info.dest !== info.path);

  async function install() {
    if (!info) return;
    busy = true;
    error = null;
    try {
      done = await api.installAppImage(info.path, info.sha256, replace);
      store.installedTick++;
      store.showToast(t("{name}: instalada", { name: info.name }));
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function open() {
    if (!done || !info) return;
    try {
      await api.launchLocal(done);
      store.showToast(t("Abriendo {name}…", { name: info.name }));
      close();
    } catch (e) {
      error = String(e);
    }
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      store.showToast(t("SHA-256 copiado"));
    } catch {
      store.showToast(t("No se pudo copiar: selecciona el texto y usa Ctrl+C"), "error");
    }
  }
</script>

<Modal onclose={close} width={560}>
  {#if !info && !error}
    <div class="head">
      <div class="skeleton" style="width:64px;height:64px;border-radius:16px"></div>
      <div style="flex:1"><div class="skeleton" style="height:20px;width:50%"></div><div class="skeleton" style="height:12px;width:70%;margin-top:10px"></div></div>
    </div>
    <p class="muted small">{t("Leyendo el AppImage y calculando su SHA-256…")}</p>
  {:else if info}
    <div class="head">
      <AppIcon src={info.icon} name={info.name} size={64} />
      <div class="title">
        <h2>{done ? t("{name} está instalada", { name: info.name }) : t("¿Instalar {name}?", { name: info.name })}</h2>
        {#if info.summary}<p class="muted">{info.summary}</p>{/if}
      </div>
    </div>

    <dl>
      <dt>{t("Origen")}</dt>
      <dd>
        <span class="selectable" title={info.path}>{home(info.path)}</span>
        {#if info.origin}<span class="muted">{t("Se actualiza desde {origin}", { origin: info.origin })}</span>{/if}
      </dd>
      {#if info.version}<dt>{t("Versión")}</dt><dd class="selectable">{info.version}</dd>{/if}
      <dt>{t("Tamaño")}</dt>
      <dd>{bytes(info.size)}</dd>
      <dt>{t("Firma")}</dt>
      <dd>
        {#if info.signed}
          {t("Trae una firma incrustada, pero no hay una clave de confianza con la que comprobarla.")}
        {:else}
          {t("Sin firma.")}
        {/if}
        <span class="muted">{t("Instálalo solo si lo descargaste de la web oficial de la app.")}</span>
      </dd>
      <dt>SHA-256</dt>
      <dd class="sha">
        <code class="selectable">{info.sha256}</code>
        <button class="icon-btn mini" title={t("Copiar")} aria-label={t("Copiar SHA-256")} onclick={() => info && copy(info.sha256)}><Icon name="doc" size={15} /></button>
        <span class="muted">{t("Si la web de la app publica esta suma, compárala.")}</span>
      </dd>
      {#if !done}
        <dt>{t("Quedará en")}</dt>
        <dd>
          <span class="selectable">{home(info.dest)}</span>
          <span class="muted">{moving ? t("Se mueve allí y se añade al menú de aplicaciones.") : t("Ya está allí: solo se añade al menú de aplicaciones.")}</span>
        </dd>
      {/if}
    </dl>

    {#if info.fuse2}
      <div class="fuse">
        <Icon name="warn" size={18} />
        <span>{t("Este AppImage necesita FUSE 2 para abrirse y no lo tienes instalado.")}</span>
        <button class="btn small tonal" onclick={() => store.installFuse2()}>{t("Instalar FUSE 2")}</button>
      </div>
    {/if}

    {#if info.replaces && !done}
      <label class="replace">
        <input type="checkbox" bind:checked={replace} />
        <span>
          {t("Reemplazar la versión que ya tienes")}
          <span class="muted selectable">{t("{path} va a la papelera; tus ajustes y datos se quedan.", { path: home(info.replaces[1]) })}</span>
        </span>
      </label>
    {/if}
  {/if}

  {#if error}<p class="err selectable"><Icon name="warn" size={16} />{error}</p>{/if}

  <div class="buttons">
    {#if done}
      <button class="btn text" onclick={close}>{t("Cerrar")}</button>
      <button class="btn filled" onclick={open}><Icon name="external" size={18} />{t("Abrir")}</button>
    {:else}
      <button class="btn text" onclick={close}>{t("Cancelar")}</button>
      <button class="btn filled" disabled={!info || busy} onclick={install}>
        {#if busy}<span class="spinner"></span>{:else}<Icon name="download" size={18} />{/if}{t("Instalar")}
      </button>
    {/if}
  </div>
</Modal>

<style>
  .head {
    display: flex;
    gap: 16px;
    align-items: center;
    margin-bottom: 16px;
  }
  .title {
    min-width: 0;
  }
  h2 {
    font-size: 20px;
    margin-bottom: 4px;
  }
  dl {
    display: grid;
    grid-template-columns: 100px minmax(0, 1fr);
    gap: 10px 14px;
    padding: 14px 16px;
    border-radius: 14px;
    background: var(--surface-container);
    font-size: 13px;
  }
  dt {
    color: var(--on-surface-variant);
  }
  dd {
    display: grid;
    gap: 2px;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  dd .muted {
    font-size: 12px;
  }
  .sha {
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
  }
  .sha .muted {
    grid-column: 1 / -1;
  }
  code {
    font-family: "JetBrains Mono", ui-monospace, monospace;
    font-size: 11.5px;
    overflow-wrap: anywhere;
  }
  .mini {
    width: 28px;
    height: 28px;
  }
  .fuse {
    display: flex;
    gap: 10px;
    align-items: center;
    margin-top: 12px;
    padding: 10px 14px;
    border-radius: 14px;
    background: var(--error-container);
    color: var(--on-error-container);
    font-size: 13px;
  }
  .fuse span {
    flex: 1;
  }
  .replace {
    display: flex;
    gap: 10px;
    align-items: start;
    margin-top: 12px;
    padding: 12px 14px;
    border-radius: 14px;
    background: var(--surface-container);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
  }
  .replace > span {
    display: grid;
    gap: 2px;
  }
  .replace .muted {
    font-weight: 400;
    font-size: 12px;
  }
  .replace input {
    width: 18px;
    height: 18px;
    margin-top: 1px;
    accent-color: var(--primary);
  }
  .small {
    font-size: 13px;
  }
  .err {
    display: flex;
    gap: 8px;
    align-items: start;
    margin-top: 12px;
    color: var(--error);
    white-space: pre-wrap;
    font-size: 13px;
  }
  .buttons {
    display: flex;
    justify-content: end;
    gap: 8px;
    margin-top: 20px;
  }
  .spinner {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    border: 2px solid currentColor;
    border-right-color: transparent;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
