<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { fly } from "svelte/transition";
  import { api, type AppUpdateInfo } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";

  // Aviso de versión nueva de la propia Linux Store. Se mira al rato de abrir
  // y cada 6 horas; sin red no se dice nada. Para verlo sin una versión nueva:
  // localStorage["ls-debug-update"] = '{"current":"1.1.0","version":"9.9.9","notes":""}'
  let info = $state<AppUpdateInfo | null>(null);
  let phase = $state<"offer" | "working" | "restart" | "command">("offer");
  let error = $state<string | null>(null);
  let command = $state("");
  let later: string | null = null;

  async function check() {
    if (info) return;
    let found: AppUpdateInfo | null = null;
    try {
      const debug = localStorage.getItem("ls-debug-update");
      found = debug ? JSON.parse(debug) : await api.appUpdateCheck();
    } catch {
      return;
    }
    if (found && found.version !== later) {
      phase = "offer";
      error = null;
      info = found;
    }
  }
  $effect(() => {
    const first = setTimeout(check, 5000);
    const every = setInterval(check, 6 * 3600 * 1000);
    return () => {
      clearTimeout(first);
      clearInterval(every);
    };
  });

  /** Reiniciar cortaría una instalación en marcha. */
  const busy = $derived(Object.values(store.jobs).some((j) => j.state === "queued" || j.state === "running"));
  async function install() {
    phase = "working";
    error = null;
    try {
      const r = await api.appUpdateInstall();
      if (r === "restart") {
        phase = "restart";
        if (!busy) await api.appRestart();
      } else {
        command = r.command;
        phase = "command";
      }
    } catch (e) {
      error = String(e);
      phase = "offer";
    }
  }
  async function copy() {
    try {
      await navigator.clipboard.writeText(command);
      store.showToast(t("Comando copiado"));
    } catch {
      store.showToast(t("No se pudo copiar: selecciona el texto y usa Ctrl+C"), "error");
    }
  }
  function dismiss() {
    later = info?.version ?? null;
    info = null;
  }
</script>

{#if info}
  <div class="notice elevated" role="status" transition:fly={{ y: 16, duration: 220 }}>
    <h2>{phase === "restart" ? t("Linux Store {version} está lista", { version: info.version }) : t("Hay una versión nueva: {version}", { version: info.version })}</h2>
    {#if phase === "command"}
      <p>{t("La app está en una carpeta del sistema. Ya está descargada y verificada; termina con este comando y vuelve a abrirla:")}</p>
      <code class="selectable">{command}</code>
    {:else if phase === "restart"}
      <p>{busy ? t("Se aplicará al reiniciar. Espera a que termine lo que se está instalando.") : t("Reiniciando…")}</p>
    {:else if error}
      <p class="error selectable">{error}</p>
    {:else}
      <p>{info.notes || t("Tienes la {version}. Se descarga, se comprueba su firma y la app se reinicia.", { version: info.current })}</p>
    {/if}
    <div class="actions">
      {#if phase === "command"}
        <button class="btn text small" onclick={dismiss}>{t("Cerrar")}</button>
        <button class="btn filled small" onclick={copy}><Icon name="doc" />{t("Copiar comando")}</button>
      {:else if phase === "restart"}
        <button class="btn filled small" disabled={busy} onclick={() => api.appRestart()}>{t("Reiniciar")}</button>
      {:else}
        <button class="btn text small" disabled={phase === "working"} onclick={dismiss}>{t("Más tarde")}</button>
        <button class="btn filled small" disabled={phase === "working"} onclick={install}>{phase === "working" ? t("Actualizando…") : error ? t("Reintentar") : t("Actualizar")}</button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .notice {
    position: fixed;
    left: 18px;
    bottom: 18px;
    z-index: 26;
    width: min(380px, calc(100vw - 36px));
    padding: 18px;
    display: grid;
    gap: 8px;
    border-radius: var(--radius-l);
    background: var(--surface-container-highest);
    box-shadow: 0 14px 32px -12px rgb(0 0 0 / 0.55);
  }
  h2 {
    font-size: 15px;
    font-weight: 600;
  }
  p {
    font-size: 13px;
    line-height: 1.45;
    color: var(--on-surface-variant);
    white-space: pre-line;
    max-height: 130px;
    overflow-y: auto;
  }
  .error {
    color: var(--error);
  }
  code {
    padding: 8px 10px;
    border-radius: 10px;
    font: 12px/1.5 "JetBrains Mono", ui-monospace, monospace;
    background: var(--surface-container-lowest);
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    justify-content: end;
    gap: 6px;
    margin-top: 4px;
  }
</style>
