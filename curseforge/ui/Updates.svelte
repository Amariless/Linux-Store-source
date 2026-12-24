<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import { bytes, date } from "../../src/lib/format";
  import { store } from "../../src/lib/store.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import { cf, cfApi, fileName, folderOf, problem, type Update } from "./curseforge.svelte";

  /** Apartado de CurseForge en la pestaña Actualizaciones. */
  async function run(list: Update[]) {
    for (const u of list)
      try {
        await cfApi.update(u);
      } catch (e) {
        store.showToast(problem(e).text, "error");
      }
  }
  // Uno por proyecto cada vez.
  const free = $derived(cf.updates.filter((u, i) => !store.busy[`curseforge:${u.project}`] && cf.updates.findIndex((x) => x.project === u.project) === i));
</script>

<section class="group card">
  <div class="ghead">
    <h2><span class="badge">CurseForge</span>{t("Mods y añadidos")} <span class="muted dl">· {cf.updates.length}</span></h2>
    {#if cf.updates.length > 1}<button class="btn filled" disabled={!free.length} onclick={() => run(free)}><Icon name="download" />{t("Actualizar todo")}</button>{/if}
  </div>
  <p class="muted note">{t("Solo se ofrecen versiones para lo mismo que la que tienes (juego y cargador). Al cambiarlas, una partida empezada puede necesitar la anterior: haz antes una copia si te importa.")}</p>
  {#each cf.updates as u (u.path)}
    {@const job = store.busy[`curseforge:${u.project}`]}
    <div class="app">
      <span class="who"><span class="name">{u.name}</span><span class="muted" title={u.path}>{folderOf(u.path)}</span></span>
      <span class="ver selectable"><span class="muted">{fileName(u.path)}</span><Icon name="chevron" size={14} /><span class="new">{u.new}</span></span>
      <span class="muted size">{bytes(u.size)}<br />{date(u.date)}</span>
      {#if job}<span class="muted" role="status">{Math.round((job.progress ?? 0) * 100)} %</span>
      {:else}<button class="btn small text" aria-label="{t('Actualizar')}: {u.name}" onclick={() => run([u])}>{t("Actualizar")}</button>{/if}
    </div>
  {/each}
</section>

<style>
  .group {
    margin-bottom: 14px;
    padding: 18px 20px;
  }
  .ghead {
    display: flex;
    gap: 16px;
    align-items: start;
    justify-content: space-between;
  }
  h2 {
    display: flex;
    gap: 10px;
    align-items: center;
    font-size: 16px;
  }
  .dl {
    font-size: 14px;
    font-weight: 500;
  }
  .note {
    max-width: 90ch;
    margin: 10px 0;
    font-size: 12px;
    line-height: 1.45;
  }
  .app {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.3fr) 90px 90px;
    gap: 12px;
    align-items: center;
    padding: 8px 4px;
    border-top: 1px solid color-mix(in srgb, var(--outline-variant) 50%, transparent);
    font-size: 12px;
  }
  .who {
    display: grid;
    min-width: 0;
  }
  .who span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    font-size: 14px;
    font-weight: 500;
  }
  .ver {
    display: flex;
    gap: 8px;
    align-items: center;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .ver :global(svg) {
    flex: none;
  }
  .new {
    color: var(--primary-text);
  }
  .size {
    text-align: right;
  }
</style>
