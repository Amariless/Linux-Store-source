<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  let { id, onchange }: { id: string; onchange?: () => void } = $props();
  const languages = $derived(store.env?.languages ?? []);
  const system = $derived(languages.find((l) => l.code === store.env?.system_language)?.name ?? "English");
</script>

<select
  {id}
  value={store.env?.settings.language ?? "auto"}
  onchange={async (e) => {
    const code = e.currentTarget.value;
    if (await store.saveSettings({ language: code === "auto" ? null : code })) onchange?.();
  }}
>
  <option value="auto">{t("Automático ({name})", { name: system })}</option>
  {#each languages as l (l.code)}<option value={l.code}>{l.name}</option>{/each}
</select>

<style>
  select {
    height: 40px;
    min-width: 240px;
    padding: 0 14px;
    border-radius: 12px;
    border: 1px solid var(--outline-variant);
    background: var(--surface-container);
    color: var(--on-surface);
    font: inherit;
  }
</style>
