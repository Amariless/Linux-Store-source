<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { slide } from "svelte/transition";
  import { api, type RepairPlan } from "../lib/api";
  import { bytes } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { target }: { target: NonNullable<typeof store.repairTarget> } = $props();
  let plan = $state<RepairPlan | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  /** También la parte del programa que vive en la carpeta personal (Steam). */
  let home = $state(true);
  let showCmd = $state(false);
  const close = () => (store.repairTarget = null);
  const tilde = (p: string) => p.replace(/^\/home\/[^/]+/, "~");

  async function load() {
    error = null;
    plan = null;
    try {
      plan = await api.repairPlan(target.source, target.id, target.scope);
    } catch (e) {
      error = String(e);
    }
  }
  load();

  async function go() {
    busy = true;
    error = null;
    try {
      await api.repair(target.source, target.id, target.scope, !!plan?.home && home);
      close();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal onclose={close} width={520}>
  <h2>{t("Reparar {name}", { name: target.name })}</h2>
  <p class="muted">{t("Vuelve a descargar e instalar la misma versión del programa. Tus datos, cuentas y ajustes se quedan como están.")}</p>

  {#if plan}
    {#if plan.running}
      <p class="warn"><Icon name="warn" size={16} />{t("{name} está abierta: ciérrala antes de seguir.", { name: target.name })}<button class="btn small text" onclick={load}>{t("Ya está cerrada")}</button></p>
    {/if}
    {#if plan.home}
      <label class="home">
        <input type="checkbox" bind:checked={home} />
        <span>
          <span class="label">{t("Reparar también el programa de tu carpeta personal")}</span>
          <span class="muted small">{t("El paquete de {name} es solo un lanzador: el programa está en {dir}. Se mueven {size} a la papelera y se descargan de nuevo al abrirlo. Juegos, partidas, sesión y versiones de Proton no se tocan.", { name: target.name, dir: tilde(plan.home.dir), size: bytes(plan.home.size) })}</span>
        </span>
      </label>
    {/if}
    <button class="toggle" onclick={() => (showCmd = !showCmd)} aria-expanded={showCmd}>
      <span class:rot={showCmd}><Icon name="chevron" size={14} /></span>{t("Comando que se ejecutará")}
    </button>
    {#if showCmd}<pre class="cmd selectable" transition:slide={{ duration: 220 }}>{plan.commands.map((c) => c.join(" ")).join("\n")}</pre>{/if}
  {:else if !error}
    <div class="skeleton" style="height:64px;margin-top:16px;border-radius:14px"></div>
  {/if}

  {#if error}<p class="err selectable" role="alert">{error}</p>{/if}
  <div class="buttons">
    <button class="btn text" onclick={close}>{t("Cancelar")}</button>
    <button class="btn filled" disabled={busy || !plan || plan.running} onclick={go}><Icon name="tool" size={18} />{t("Reparar")}</button>
  </div>
</Modal>

<style>
  h2 {
    font-size: 20px;
    margin-bottom: 6px;
  }
  .home {
    display: grid;
    grid-template-columns: 22px minmax(0, 1fr);
    gap: 12px;
    margin-top: 16px;
    padding: 12px 14px;
    border-radius: 14px;
    background: var(--surface-container);
    cursor: pointer;
  }
  .home > span {
    display: grid;
    gap: 4px;
  }
  .home input {
    width: 18px;
    height: 18px;
    margin: 2px;
    accent-color: var(--primary);
  }
  .label {
    font-weight: 500;
  }
  .small {
    font-size: 13px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .warn {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-top: 14px;
    padding: 8px 14px;
    border-radius: 12px;
    background: var(--error-container);
    color: var(--on-error-container);
    font-size: 13px;
  }
  .warn .btn {
    margin-left: auto;
    color: inherit;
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
