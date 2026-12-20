<script lang="ts">
  import { i18n, t, tk } from "../lib/i18n.svelte";
  import { api, type AppBackup, type ResetPlan } from "../lib/api";
  import { bytes } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { target }: { target: NonNullable<typeof store.resetTarget> } = $props();
  let plan = $state<ResetPlan | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let picked = $state<Record<string, boolean>>({});
  /** Hay que decir que se ha entendido: la app quedará como recién instalada. */
  let sure = $state(false);
  const close = () => (store.resetTarget = null);
  const tilde = (p: string) => p.replace(/^\/home\/[^/]+/, "~");
  const AREA: Record<string, string> = { config: tk("Ajustes"), cache: tk("Caché"), state: tk("Estado"), data: tk("Datos") };

  async function load() {
    try {
      const p = await api.resetPlan(target.source, target.id);
      picked = Object.fromEntries(p.items.map((i) => [i.path, i.checked]));
      plan = p;
    } catch (e) {
      error = String(e);
    }
  }
  load();

  const chosen = $derived((plan?.items ?? []).filter((i) => picked[i.path]));
  const total = $derived(chosen.reduce((a, i) => a + i.size, 0));

  /** «20261220-031500» → fecha y hora en el idioma de la interfaz. */
  function when(b: AppBackup): string {
    const m = b.id.match(/^(\d{4})(\d\d)(\d\d)-(\d\d)(\d\d)(\d\d)/);
    if (!m) return b.id;
    const [y, mo, d, h, mi, s] = m.slice(1).map(Number);
    return new Date(y, mo - 1, d, h, mi, s).toLocaleString(i18n.locale, { dateStyle: "long", timeStyle: "short" });
  }

  async function run(f: () => Promise<unknown>, done: string, end = false) {
    busy = true;
    error = null;
    try {
      await f();
      store.showToast(done);
      if (end) close();
      else await load();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  const reset = () => run(() => api.resetData(target.source, target.id, chosen.map((i) => i.path)), t("{name}: datos restablecidos, con copia", { name: target.name }), true);
  const restore = (b: AppBackup) => run(() => api.restoreBackup(target.source, target.id, b.id), t("{name}: copia restaurada", { name: target.name }), true);
  const discard = (b: AppBackup) => run(() => api.discardBackup(target.source, target.id, b.id), t("Copia enviada a la papelera"));
</script>

<Modal onclose={close} width={560}>
  <h2>{t("Restablecer los datos de {name}", { name: target.name })}</h2>
  <p class="muted">{t("La app queda como recién instalada: sin tus cuentas, ajustes ni lo que guarde dentro. Antes se hace una copia, que puedes devolver a su sitio desde aquí.")}</p>

  {#if !plan && !error}
    <div class="skeleton" style="height:120px;margin-top:16px;border-radius:14px"></div>
  {:else if plan}
    {#if plan.blocked}
      <p class="note"><Icon name="shield" size={16} />{plan.blocked}</p>
    {:else if plan.items.length}
      {#if plan.running}<p class="warn"><Icon name="warn" size={16} />{t("{name} está abierta: ciérrala antes de seguir.", { name: target.name })}<button class="btn small text" onclick={load}>{t("Ya está cerrada")}</button></p>{/if}
      <div class="group">
        {#each plan.items as i (i.path)}
          <label class="item">
            <input type="checkbox" bind:checked={picked[i.path]} />
            <span class="what">
              <span class="label">{t(AREA[i.kind] ?? "Datos")}</span>
              <span class="path muted selectable" title={i.path}>{tilde(i.path)}</span>
              {#if i.note}<span class="path">{i.note}</span>{/if}
            </span>
            <span class="muted size">{bytes(i.size)}</span>
          </label>
        {/each}
      </div>
      <label class="sure"><input type="checkbox" bind:checked={sure} />{t("Entiendo que {name} dejará de tener mis datos hasta que restaure la copia", { name: target.name })}</label>
    {:else}
      <p class="note"><Icon name="check" size={16} />{t("No se han encontrado ajustes ni datos suyos.")}</p>
    {/if}

    {#if plan.backups.length}
      <h3>{t("Copias guardadas")}</h3>
      <div class="group">
        {#each plan.backups as b (b.id)}
          <div class="item copy">
            <span class="what"><span class="label">{when(b)}</span><span class="path muted">{bytes(b.size)}</span></span>
            <button class="btn small text" disabled={busy} onclick={() => discard(b)}>{t("A la papelera")}</button>
            <button class="btn small tonal" disabled={busy} onclick={() => restore(b)}>{t("Restaurar")}</button>
          </div>
        {/each}
      </div>
    {/if}
  {/if}

  {#if error}<p class="err selectable" role="alert">{error}</p>{/if}
  <div class="buttons">
    {#if chosen.length && !plan?.blocked}<span class="muted total">{t("Copia de {size}", { size: bytes(total) })}</span>{/if}
    <button class="btn text" onclick={close}>{plan && (plan.blocked || !plan.items.length) ? t("Cerrar") : t("Cancelar")}</button>
    {#if plan && !plan.blocked && plan.items.length}
      <button class="btn danger" disabled={busy || plan.running || !sure || !chosen.length} onclick={reset}>{t("Hacer copia y restablecer")}</button>
    {/if}
  </div>
</Modal>

<style>
  h2 {
    font-size: 20px;
    margin-bottom: 6px;
  }
  h3 {
    font-size: 13px;
    font-weight: 600;
    color: var(--on-surface-variant);
    margin: 18px 0 6px;
  }
  .group {
    display: grid;
    margin-top: 14px;
    border-radius: 14px;
    overflow: hidden;
    background: var(--surface-container);
  }
  h3 + .group {
    margin-top: 0;
  }
  .item {
    display: grid;
    grid-template-columns: 22px minmax(0, 1fr) auto;
    gap: 12px;
    align-items: center;
    padding: 10px 14px;
    cursor: pointer;
  }
  .item.copy {
    grid-template-columns: minmax(0, 1fr) auto auto;
    gap: 4px;
    cursor: default;
  }
  .item + .item {
    border-top: 1px solid color-mix(in srgb, var(--outline-variant) 50%, transparent);
  }
  input[type="checkbox"] {
    flex: none;
    width: 18px;
    height: 18px;
    margin: 0 2px;
    accent-color: var(--primary);
  }
  .what {
    display: grid;
    min-width: 0;
  }
  .label {
    font-weight: 500;
    font-size: 14px;
  }
  .path {
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .size {
    font-size: 12px;
    white-space: nowrap;
  }
  .sure {
    display: flex;
    gap: 10px;
    align-items: center;
    margin-top: 14px;
    font-size: 13px;
    cursor: pointer;
  }
  .note,
  .warn {
    display: flex;
    gap: 10px;
    align-items: center;
    margin-top: 14px;
    padding: 10px 14px;
    border-radius: 12px;
    font-size: 13px;
    line-height: 1.45;
    background: var(--surface-container);
  }
  .note :global(svg),
  .warn :global(svg) {
    flex: none;
  }
  .warn {
    padding-block: 8px;
    background: var(--error-container);
    color: var(--on-error-container);
  }
  .warn .btn {
    margin-left: auto;
    color: inherit;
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
    align-items: center;
    gap: 8px;
    margin-top: 20px;
  }
  .total {
    margin-right: auto;
    font-size: 13px;
  }
</style>
