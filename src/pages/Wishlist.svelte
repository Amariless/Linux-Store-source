<script lang="ts">
  import { t, tn } from "../lib/i18n.svelte";
  import { api, type Wish, type WishStore } from "../lib/api";
  import { SOURCE_ORDER, SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import { wishlist } from "../lib/wishlist.svelte";
  import { cfApi, type Project } from "../../curseforge/ui/curseforge.svelte";
  import AppIcon from "../components/AppIcon.svelte";
  import Icon from "../components/Icon.svelte";

  const label = (s: WishStore) => (s === "github" ? "GitHub" : SOURCE_SHORT[s]);
  const place = (s: WishStore) => (s === "github" ? 10 : s === "itch" ? 11 : s === "curseforge" ? 12 : SOURCE_ORDER[s]);

  /** CurseForge no deja guardar sus datos: el nombre se pide al abrir esto. */
  let mods = $state.raw<Map<string, Project> | null>(null);
  const modIds = $derived(wishlist.list.filter((w) => w.store === "curseforge").map((w) => Number(w.id)));
  let asked = "";
  $effect(() => {
    if (store.tab !== "wishlist") return;
    // Si lo de la distro y Flathub sigue estando se sabe con el catálogo.
    store.catalogTick;
    wishlist.load();
    api.wishCheck().catch(() => {});
  });
  $effect(() => {
    const k = modIds.join();
    if (store.tab !== "wishlist" || !store.curseforge || !k || k === asked) return;
    asked = k;
    cfApi.projects(modIds).then(
      (v) => (mods = new Map(v.map((p) => [String(p.id), p]))),
      () => (asked = ""),
    );
  });

  interface Row extends Wish {
    /** Por qué no se puede abrir, si es el caso. */
    why: string;
    /** El icono está en el equipo o hay que pedirlo. */
    logo: string | null;
  }
  const row = (w: Wish): Row => {
    const mod = w.store === "curseforge" ? mods?.get(w.id) : undefined;
    const off = w.store === "curseforge" ? !store.curseforge : store.isHidden(w.store);
    const missing = !["github", "itch", "curseforge"].includes(w.store) && !!store.env && !store.env.sources.some((s) => s.kind === w.store && s.available);
    const gone = w.gone || (w.store === "curseforge" && !!mods && !mod);
    return {
      ...w,
      name: w.name || mod?.name || t("Proyecto {id}", { id: w.id }),
      by: w.by || mod?.author || "",
      logo: w.icon ?? mod?.logo ?? null,
      gone,
      why: off ? t("Tienda desactivada en Ajustes") : missing ? t("Este equipo no tiene esa tienda") : gone ? t("Ya no está en su tienda") : "",
    };
  };
  const groups = $derived(
    [...new Set(wishlist.list.map((w) => w.store))]
      .sort((a, b) => place(a) - place(b))
      .map((s) => ({ store: s, items: wishlist.list.filter((w) => w.store === s).map(row) })),
  );
  async function remove(w: Row) {
    try {
      await wishlist.remove(w);
      store.showToast(t("{name} ya no está en tus deseados", { name: w.name }));
    } catch (e) {
      store.showToast(String(e), "error");
    }
  }
</script>

<div class="page">
  <h1 class="page-title">{t("Deseados")}</h1>
  <p class="muted">{wishlist.list.length ? tn(wishlist.list.length, "{n} guardado en este equipo", "{n} guardados en este equipo") : t("Lo que te interesa, de todas las tiendas. Se guarda solo en este equipo.")}</p>

  {#each groups as g (g.store)}
    <section>
      <h2 class="section-title">{label(g.store)} <span class="muted n">{g.items.length}</span></h2>
      <div class="grid">
        {#each g.items as w (w.id)}
          <div class="wish card" class:off={!!w.why}>
            <button class="open" disabled={!!w.why} onclick={() => store.openWish(w)}>
              <AppIcon src={w.logo} name={w.name} size={56} />
              <span class="text">
                <span class="name">{w.name}</span>
                {#if w.by}<span class="by">{w.by}</span>{/if}
                {#if w.why}<span class="why">{w.gone ? t("No disponible") : ""}{w.gone ? " · " : ""}{w.why}</span>
                {:else if w.store === "itch"}<span class="by">{w.price ?? t("Gratis")}</span>{/if}
              </span>
            </button>
            <button class="icon-btn kept" title={t("Quitar de deseados")} aria-label={t("Quitar {name} de tus deseados", { name: w.name })} onclick={() => remove(w)}><Icon name="heart" size={18} /></button>
          </div>
        {/each}
      </div>
    </section>
  {:else}
    <div class="empty">
      <Icon name="heart" />
      <p>{t("Aún no has guardado nada. Pulsa el corazón de una tarjeta o de una ficha para tenerla aquí.")}</p>
    </div>
  {/each}
</div>

<style>
  section {
    margin-top: 28px;
  }
  .section-title {
    margin-bottom: 12px;
  }
  .n {
    font-size: 14px;
    font-weight: 500;
  }
  .grid {
    grid-template-columns: repeat(auto-fill, minmax(290px, 1fr));
  }
  .wish {
    display: flex;
    gap: 4px;
    align-items: center;
    padding-right: 8px;
    background: var(--surface-container-low);
    transition: background-color var(--t-fast) var(--ease);
  }
  :global(html.pi) .wish:not(.off):hover {
    background: var(--card-hover);
  }
  .open {
    display: flex;
    flex: 1;
    gap: 14px;
    align-items: center;
    min-width: 0;
    min-height: 88px;
    padding: 12px 0 12px 14px;
    text-align: left;
  }
  .off :global(.icon) {
    filter: grayscale(1);
    opacity: 0.6;
  }
  .text {
    display: grid;
    gap: 2px;
    min-width: 0;
  }
  .name {
    font-size: 15px;
    font-weight: 600;
  }
  .name,
  .by {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .by,
  .why {
    font-size: 12.5px;
    color: var(--on-surface-variant);
  }
  .kept {
    flex: none;
    color: var(--error);
  }
  .kept :global(svg) {
    fill: currentColor;
  }
</style>
