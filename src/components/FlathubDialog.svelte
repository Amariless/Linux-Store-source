<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { slide } from "svelte/transition";
  import { api, type FlathubPlan } from "../lib/api";
  import { bytes } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let plan = $state<FlathubPlan | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let showCmd = $state(false);
  const close = () => (store.flathubOpen = false);
  api.flathubPlan().then(
    (p) => (plan = p),
    (e) => (error = String(e)),
  );

  async function go() {
    busy = true;
    error = null;
    try {
      await store.setupFlathub(plan?.package?.source ?? null);
      close();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal onclose={close} width={560}>
  <h2>{t("Activar Flathub")}</h2>
  <p class="muted">{t("Flathub publica miles de apps que funcionan igual en cualquier distribución. Cada una trae sus propias dependencias y no toca los paquetes del sistema.")}</p>

  {#if plan}
    <ul>
      {#if plan.package}
        <li>
          <Icon name="box" size={18} />
          <div>
            <span class="label">{t("Instalar flatpak {version}", { version: plan.package.version })}</span>
            <span class="muted small">{t("{origin} · {size} de descarga", { origin: plan.package.origin, size: bytes(plan.package.download_size) })}</span>
            {#each plan.package.signing.keys as k}<span class="mono muted selectable">{k}</span>{/each}
          </div>
        </li>
      {/if}
      <li>
        <Icon name="key" size={18} />
        <div>
          <span class="label">{t("Añadir el repositorio de Flathub, solo para tu usuario")}</span>
          <span class="mono muted selectable">{plan.url}</span>
          <span class="muted small">{t("Solo se añade si el servidor entrega esta clave de firma:")}</span>
          <span class="mono muted selectable">{plan.key}</span>
        </div>
      </li>
    </ul>
    {#if plan.package}
      <p class="muted small">{t("Se pedirá autorización de administrador con polkit. Linux Store nunca ve ni guarda tu contraseña.")} {t("Las apps de Flathub saldrán en el menú del sistema cuando vuelvas a iniciar sesión; desde aquí se abren sin esperar.")}</p>
    {/if}
    <button class="toggle" onclick={() => (showCmd = !showCmd)} aria-expanded={showCmd}>
      <span class:rot={showCmd}><Icon name="chevron" size={14} /></span>{t("Comando que se ejecutará")}
    </button>
    {#if showCmd}<pre class="cmd selectable" transition:slide={{ duration: 220 }}>{[...(plan.package?.commands ?? []), plan.command].map((c) => c.join(" ")).join("\n")}</pre>{/if}
  {:else if !error}
    <div class="skeleton" style="height:120px;margin-top:16px;border-radius:14px"></div>
  {/if}

  {#if error}<p class="err selectable" role="alert">{error}</p>{/if}
  <div class="buttons">
    <button class="btn text" onclick={close}>{t("Cancelar")}</button>
    <button class="btn filled" disabled={busy || !plan} onclick={go}><Icon name="check" size={18} />{busy ? t("Activando…") : t("Activar")}</button>
  </div>
</Modal>

<style>
  h2 {
    font-size: 20px;
    margin-bottom: 6px;
  }
  ul {
    list-style: none;
    margin: 18px 0 14px;
    padding: 0;
    display: grid;
    gap: 16px;
  }
  li {
    display: grid;
    grid-template-columns: 18px minmax(0, 1fr);
    gap: 12px;
  }
  li > div {
    display: grid;
    gap: 3px;
  }
  .label {
    font-weight: 500;
  }
  .small {
    font-size: 13px;
    line-height: 1.45;
  }
  .mono {
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .toggle {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 14px;
    font-size: 13px;
    color: var(--on-surface-variant);
  }
  .toggle span {
    display: grid;
    transition: transform var(--t-fast) var(--ease);
  }
  .toggle .rot {
    transform: rotate(90deg);
  }
  .cmd {
    margin: 8px 0 0;
    padding: 10px 12px;
    border-radius: 12px;
    background: var(--surface-container);
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .err {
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
</style>
