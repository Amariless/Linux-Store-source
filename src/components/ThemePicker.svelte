<script lang="ts">
  import { api, type Settings, type Theme } from "../lib/api";
  import { t, tk } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import { apply, systemMode } from "../lib/theme";
  import Icon from "./Icon.svelte";
  let { labelledby }: { labelledby: string } = $props();

  type Choice = Settings["theme"];
  const THEMES: { id: Choice; label: string; hint: string }[] = [
    { id: "auto", label: tk("Automático"), hint: tk("Claro u oscuro, como tu escritorio") },
    { id: "light", label: tk("Claro"), hint: "" },
    { id: "dark", label: tk("Oscuro"), hint: "" },
    { id: "system", label: tk("Sistema"), hint: tk("Con los colores de tu escritorio") },
  ];
  const current = $derived(store.env?.settings.theme ?? "auto");

  // Cada muestra lleva los colores de verdad de ese tema en este equipo.
  let samples = $state.raw<Partial<Record<Choice, Theme["colors"]>>>({});
  $effect(() => {
    store.themeTick;
    Promise.all(THEMES.map((x) => api.theme(systemMode(), x.id).then((r) => [x.id, r.colors] as const))).then(
      (l) => (samples = Object.fromEntries(l)),
      () => {},
    );
  });
  const style = (c: Theme["colors"] | undefined) =>
    c ? `--bg:${c.surface};--bar:${c.surfaceContainerLowest};--card:${c.surfaceContainer};--line:${c.outlineVariant};--ink:${c.onSurface};--accent:${c.primary}` : "";

  async function pick(theme: Choice) {
    if (theme !== current && (await store.saveSettings({ theme }))) await apply();
  }
</script>

<div class="themes" role="group" aria-labelledby={labelledby}>
  {#each THEMES as x (x.id)}
    <button class="theme" class:on={current === x.id} aria-pressed={current === x.id} title={x.hint ? t(x.hint) : undefined} onclick={() => pick(x.id)}>
      <span class="mini" class:ready={!!samples[x.id]} style={style(samples[x.id])} aria-hidden="true">
        <i class="bar"></i>
        <i class="card"><b></b><u></u></i>
        <i class="card"><b></b><u></u></i>
      </span>
      <span class="name">{t(x.label)}{#if current === x.id}<Icon name="check" size={14} />{/if}</span>
    </button>
  {/each}
</div>

<style>
  .themes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(104px, 1fr));
    gap: 10px;
  }
  .theme {
    display: grid;
    gap: 8px;
    padding: 6px 6px 9px;
    border-radius: 14px;
    box-shadow: inset 0 0 0 1px var(--outline-variant);
    text-align: center;
    transition:
      background-color var(--t-fast) var(--ease),
      box-shadow var(--t-fast) var(--ease);
  }
  :global(html.pi) .theme:hover {
    background: color-mix(in srgb, var(--on-surface) 6%, transparent);
  }
  .theme.on {
    box-shadow: inset 0 0 0 2px var(--primary-text);
  }
  .mini {
    display: grid;
    grid-template: 12px 1fr / 1fr 1fr;
    gap: 6px;
    height: 72px;
    padding-bottom: 7px;
    border-radius: 9px;
    overflow: hidden;
    background: var(--surface-container);
  }
  .mini.ready {
    background: var(--bg);
    box-shadow: inset 0 0 0 1px var(--line);
  }
  .mini:not(.ready) i {
    visibility: hidden;
  }
  .bar {
    grid-column: 1 / -1;
    background: var(--bar);
    border-bottom: 1px solid var(--line);
  }
  .card {
    display: grid;
    align-content: center;
    gap: 5px;
    padding: 0 7px;
    margin-left: 7px;
    border-radius: 6px;
    background: var(--card);
  }
  .card:last-child {
    margin: 0 7px 0 0;
  }
  .card b {
    width: 14px;
    height: 14px;
    border-radius: 4px;
    background: var(--accent);
  }
  .card u {
    height: 4px;
    border-radius: 2px;
    background: var(--ink);
    opacity: 0.75;
  }
  .name {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    font-size: 13px;
    font-weight: 500;
    min-height: 18px;
  }
</style>
