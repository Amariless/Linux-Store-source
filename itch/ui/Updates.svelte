<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import { bytes } from "../../src/lib/format";
  import { store } from "../../src/lib/store.svelte";
  import AppIcon from "../../src/components/AppIcon.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import { itch, itchApi, problem, type Update } from "./itch.svelte";

  /** Apartado de itch.io en la pestaña Actualizaciones. */
  async function run(list: Update[]) {
    for (const u of list)
      try {
        await itchApi.update(u.id);
      } catch (e) {
        store.showToast(problem(e).text, "error");
      }
  }
  const free = $derived(itch.updates.filter((u) => !store.busy[`itch:${u.id}`]));
</script>

<section class="group card">
  <div class="ghead">
    <h2><span class="badge">itch.io</span>{t("Juegos")} <span class="muted dl">· {itch.updates.length}</span></h2>
    {#if itch.updates.length > 1}<button class="btn filled" disabled={!free.length} onclick={() => run(free)}><Icon name="download" />{t("Actualizar todo")}</button>{/if}
  </div>
  <p class="muted note">{t("No llevan firma: vienen de la misma página de itch.io de la que instalaste cada juego.")}</p>
  {#each itch.updates as u (u.id)}
    {@const job = store.busy[`itch:${u.id}`]}
    <div class="app">
      <span class="who"><AppIcon src={itch.games.some((g) => g.id === u.id && itch.veil(g.url)) ? null : u.cover} name={u.title} size={36} /><span class="name">{u.title}</span></span>
      <span class="ver selectable"><span class="muted">{u.current || "?"}</span><Icon name="chevron" size={14} /><span class="new">{u.new === u.current ? t("nueva compilación") : u.new}</span></span>
      <span class="muted size">{u.size ? bytes(u.size) : ""}</span>
      {#if job}<span class="muted" role="status">{Math.round((job.progress ?? 0) * 100)} %</span>
      {:else}<button class="btn small text" aria-label="{t('Actualizar')}: {u.title}" onclick={() => run([u])}>{t("Actualizar")}</button>{/if}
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
    margin: 10px 0;
    font-size: 12px;
  }
  .app {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto 70px 90px;
    gap: 12px;
    align-items: center;
    padding: 6px 4px;
    border-top: 1px solid color-mix(in srgb, var(--outline-variant) 50%, transparent);
    font-size: 13px;
  }
  .who,
  .ver {
    display: flex;
    gap: 10px;
    align-items: center;
    min-width: 0;
  }
  .name {
    overflow: hidden;
    font-size: 14px;
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ver {
    font-size: 12px;
  }
  .new {
    color: var(--primary-text);
  }
  .size {
    font-size: 12px;
    text-align: right;
  }
</style>
