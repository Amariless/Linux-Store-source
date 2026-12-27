<script lang="ts">
  import { t, tk } from "../lib/i18n.svelte";
  import { api, type RemovalItem, type RemovalPlan } from "../lib/api";
  import { bytes } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { app, onclose }: { app: { desktop_id: string; name: string }; onclose: () => void } = $props();
  let plan = $state<RemovalPlan | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  /** Lo opcional marcado (carpeta de la app, datos). */
  let picked = $state<Record<string, boolean>>({});

  async function load() {
    try {
      const p = await api.localRemovalPlan(app.desktop_id);
      picked = Object.fromEntries(p.items.filter((i) => !i.required).map((i) => [i.path, i.checked]));
      plan = p;
    } catch (e) {
      error = String(e);
    }
  }
  load();

  const home = (p: string) => p.replace(/^\/home\/[^/]+/, "~");
  const items = $derived(plan?.items ?? []);
  const program = $derived(items.filter((i) => i.kind === "program" || i.kind === "folder"));
  const launchers = $derived(items.filter((i) => i.kind === "launcher"));
  const icons = $derived(items.filter((i) => i.kind === "icon"));
  const AREA: Record<string, string> = { config: tk("Ajustes"), cache: tk("Caché"), state: tk("Estado"), data: tk("Datos") };
  const data = $derived(items.filter((i) => i.kind in AREA));
  const on = (i: RemovalItem) => i.required || !!picked[i.path];
  // Lo que está dentro de una carpeta marcada ya cuenta con ella.
  const total = $derived.by(() => {
    const folders = items.filter((i) => i.kind === "folder" && on(i)).map((i) => i.path + "/");
    return items.filter((i) => on(i) && (i.kind === "folder" || !folders.some((f) => i.path.startsWith(f)))).reduce((a, i) => a + i.size, 0);
  });

  async function go() {
    if (!plan) return;
    busy = true;
    error = null;
    try {
      const r = await api.localRemove(
        app.desktop_id,
        Object.keys(picked).filter((k) => picked[k]),
      );
      store.installedTick++;
      if (r.failed.length) {
        error = `${t("No se pudo mover todo a la papelera:")}\n${r.failed.join("\n")}`;
        plan = null;
        // Se vuelve a mirar qué queda, sin borrar el motivo.
        load();
      } else {
        store.showToast(t("{name}: {size} a la papelera", { name: app.name, size: bytes(r.freed) }));
        onclose();
      }
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
</script>

{#snippet row(i: RemovalItem, label: string)}
  <label class="item" class:fixed={i.required}>
    {#if i.required}
      <span class="tick"><Icon name="check" size={16} /></span>
    {:else}
      <input type="checkbox" bind:checked={picked[i.path]} />
    {/if}
    <span class="what">
      <span class="label">{label}</span>
      <span class="path muted selectable" title={i.path}>{home(i.path)}</span>
      {#if i.note}<span class="note">{i.note}</span>{/if}
    </span>
    <span class="muted size">{bytes(i.size)}</span>
  </label>
{/snippet}

<Modal {onclose} width={560}>
  <div class="ico"><Icon name="trash" size={26} /></div>
  <h2>{plan && !program.length ? t("¿Limpiar los restos de {name}?", { name: app.name }) : t("¿Eliminar {name}?", { name: app.name })}</h2>
  <p class="muted">{t("Todo va a la papelera: si te arrepientes, lo recuperas desde allí.")}</p>

  {#if !plan && !error}
    <div class="skeleton" style="height:120px;margin-top:16px;border-radius:14px"></div>
  {:else if plan}
    {#if plan.running}
      <p class="warn"><Icon name="warn" size={16} />{t("{name} está abierta: ciérrala antes de eliminarla.", { name: app.name })}</p>
    {/if}
    <div class="group">
      {#each program as i (i.path)}
        {@render row(i, i.kind === "folder" ? t("Su carpeta") : (i.path.toLowerCase().endsWith(".appimage") ? t("El AppImage") : t("Programa")))}
      {/each}
      {#if launchers.length || icons.length}
        <div class="item fixed">
          <span class="tick"><Icon name="check" size={16} /></span>
          <span class="what">
            <span class="label">
              {launchers.length === 1 ? t("Su lanzador") : t("{n} lanzadores", { n: launchers.length })}{icons.length ? ` ${t("y")} ${icons.length === 1 ? t("su icono") : t("{n} iconos", { n: icons.length })}` : ""}
            </span>
            <span class="path muted">{launchers.some((l) => l.path.includes("/autostart/")) ? t("Del menú de aplicaciones y del inicio automático") : t("Del menú de aplicaciones")}</span>
          </span>
          <span class="muted size">{bytes([...launchers, ...icons].reduce((a, i) => a + i.size, 0))}</span>
        </div>
      {/if}
    </div>
    {#if data.length}
      <h3>{t("Ajustes y datos")}</h3>
      <div class="group">
        {#each data as i (i.path)}
          {@render row(i, t(AREA[i.kind]))}
        {/each}
      </div>
    {:else}
      <p class="muted small">{t("No se han encontrado ajustes ni datos suyos.")}</p>
    {/if}
  {/if}

  {#if error}<p class="err selectable">{error}</p>{/if}
  <div class="buttons">
    {#if plan}<span class="muted total">{t("Se liberan {size}", { size: bytes(total) })}</span>{/if}
    <button class="btn text" onclick={onclose}>{t("Cancelar")}</button>
    <button class="btn danger" disabled={busy || !plan || plan.running} onclick={go}><Icon name="trash" size={18} />{t("Mover a la papelera")}</button>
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
    margin-bottom: 6px;
  }
  h3 {
    font-size: 13px;
    font-weight: 600;
    color: var(--on-surface-variant);
    margin: 16px 0 6px;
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
  .item + .item {
    border-top: 1px solid color-mix(in srgb, var(--outline-variant) 50%, transparent);
  }
  .item.fixed {
    cursor: auto;
  }
  .tick {
    display: grid;
    place-items: center;
    color: var(--primary-text);
  }
  input[type="checkbox"] {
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
  .note {
    font-size: 12px;
    color: var(--tertiary, var(--primary));
  }
  .size {
    font-size: 12px;
    white-space: nowrap;
  }
  .small {
    font-size: 13px;
    margin-top: 14px;
  }
  .warn {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-top: 14px;
    padding: 10px 14px;
    border-radius: 12px;
    background: var(--error-container);
    color: var(--on-error-container);
    font-size: 13px;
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
