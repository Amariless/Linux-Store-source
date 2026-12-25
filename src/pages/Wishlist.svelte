<script lang="ts">
  import { t, tn } from "../lib/i18n.svelte";
  import { api, type Wish, type WishStore } from "../lib/api";
  import { SOURCE_ORDER, SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import { wishlist } from "../lib/wishlist.svelte";
  import { cfApi, type Project } from "../../curseforge/ui/curseforge.svelte";
  import { itch } from "../../itch/ui/itch.svelte";
  import AppIcon from "../components/AppIcon.svelte";
  import Icon from "../components/Icon.svelte";
  import Modal from "../components/Modal.svelte";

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
    wishlist.load().then(() => itch.recall(wishlist.list.filter((w) => w.store === "itch").map((w) => w.id)));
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
      // Un juego para adultos, sin su portada si así lo ha pedido.
      logo: w.store === "itch" && itch.veil(w.id) ? null : (w.icon ?? mod?.logo ?? null),
      gone,
      why: off ? t("Tienda desactivada en Ajustes") : missing ? t("Este equipo no tiene esa tienda") : gone ? t("Ya no está en su tienda") : "",
    };
  };
  /** La carpeta abierta; vacío: todo. */
  let open = $state("");
  const folder = $derived(wishlist.folders.includes(open) ? open : "");
  const list = $derived(folder ? wishlist.list.filter((w) => w.folder === folder) : wishlist.list);
  const groups = $derived(
    [...new Set(list.map((w) => w.store))]
      .sort((a, b) => place(a) - place(b))
      .map((s) => ({ store: s, items: list.filter((w) => w.store === s).map(row) })),
  );

  /** Qué se está haciendo con las carpetas: elegir la de algo, ponerle nombre a
   *  una (nueva, si `from` está vacío) o borrarla. */
  type Doing = { kind: "move"; w: Row } | { kind: "name"; from: string; w?: Row } | { kind: "delete"; from: string };
  let doing = $state.raw<Doing | null>(null);
  let name = $state("");
  let problem = $state("");
  const ask = (d: Doing | null) => {
    problem = "";
    name = d?.kind === "name" ? d.from : "";
    doing = d;
  };
  async function run(fn: () => Promise<void>) {
    try {
      await fn();
      ask(null);
    } catch (e) {
      problem = String(e);
    }
  }
  const move = (w: Row, to: string) => run(() => wishlist.move(w, to));
  const rename = (from: string, w?: Row) =>
    run(async () => {
      const to = name.trim();
      await wishlist.folder(from, to);
      // Rust recorta el nombre: se busca el que ha quedado.
      const made = wishlist.folders.find((f) => f === to) ?? wishlist.folders.at(-1) ?? "";
      if (w) await wishlist.move(w, made);
      else open = made;
    });
  const focus = (n: HTMLInputElement) => {
    n.focus();
    n.select();
  };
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

  {#if wishlist.list.length || wishlist.folders.length}
    <div class="bar">
      <div class="chips" role="group" aria-label={t("Carpetas")}>
        <button class="chip" class:on={!folder} aria-pressed={!folder} onclick={() => (open = "")}>{t("Todo")}</button>
        {#each wishlist.folders as f (f)}
          <button class="chip" class:on={folder === f} aria-pressed={folder === f} onclick={() => (open = f)}><Icon name="folder" size={16} /><span class="fname">{f}</span> <span class="count">{wishlist.list.filter((w) => w.folder === f).length}</span></button>
        {/each}
        <button class="chip" onclick={() => ask({ kind: "name", from: "" })}><Icon name="plus" size={16} />{t("Nueva carpeta")}</button>
      </div>
      {#if folder}
        <div class="acts">
          <button class="btn small text" onclick={() => ask({ kind: "name", from: folder })}>{t("Cambiar el nombre")}</button>
          <button class="btn small text" onclick={() => ask({ kind: "delete", from: folder })}>{t("Borrar la carpeta")}</button>
        </div>
      {/if}
    </div>
  {/if}

  {#each groups as g (g.store)}
    <section>
      <h2 class="section-title">{label(g.store)} <span class="muted n">{g.items.length}</span></h2>
      <div class="grid">
        {#each g.items as w (w.id)}
          <div class="wish card" class:off={!!w.why}>
            <button class="open" disabled={!!w.why} onclick={() => store.openWish(w)}>
              <AppIcon src={w.logo} name={w.name} size={56} />
              <span class="info">
                <span class="name">{w.name}</span>
                {#if w.by}<span class="by">{w.by}</span>{/if}
                {#if w.why}<span class="why">{w.gone ? t("No disponible") : ""}{w.gone ? " · " : ""}{w.why}</span>
                {:else if w.store === "itch"}<span class="by">{w.price ?? t("Gratis")}</span>{/if}
              </span>
            </button>
            <button class="icon-btn put" class:in={!!w.folder} title={w.folder ? t("En la carpeta «{name}»", { name: w.folder }) : t("Guardar en una carpeta")} aria-label={t("Elegir la carpeta de {name}", { name: w.name })} onclick={() => ask({ kind: "move", w })}><Icon name="folder" size={18} /></button>
            <button class="icon-btn kept" title={t("Quitar de deseados")} aria-label={t("Quitar {name} de tus deseados", { name: w.name })} onclick={() => remove(w)}><Icon name="heart" size={18} /></button>
          </div>
        {/each}
      </div>
    </section>
  {:else}
    <div class="empty">
      <Icon name={folder ? "folder" : "heart"} />
      <p>{folder ? t("Esta carpeta está vacía. Pon algo en ella desde «Todo», con el botón de la carpeta.") : t("Aún no has guardado nada. Pulsa el corazón de una tarjeta o de una ficha para tenerla aquí.")}</p>
    </div>
  {/each}
</div>

{#if doing}
  {@const d = doing}
  <Modal width={440} onclose={() => ask(null)}>
    {#if d.kind === "move"}
      <h2>{t("Carpeta de {name}", { name: d.w.name })}</h2>
      <div class="pick" role="group" aria-label={t("Carpetas")}>
        {#each ["", ...wishlist.folders] as f (f)}
          <button class="row" class:on={d.w.folder === f} aria-pressed={d.w.folder === f} onclick={() => move(d.w, f)}><Icon name={f ? "folder" : "heart"} size={18} /><span class="fname">{f || t("Sin carpeta")}</span>{#if d.w.folder === f}<Icon name="check" size={18} />{/if}</button>
        {/each}
      </div>
    {:else if d.kind === "name"}
      <h2>{d.from ? t("Cambiar el nombre") : t("Nueva carpeta")}</h2>
      <form
        id="folder"
        onsubmit={(e) => {
          e.preventDefault();
          rename(d.from, d.w);
        }}
      >
        <label for="folder-name">{t("Nombre de la carpeta")}</label>
        <input id="folder-name" type="text" maxlength="60" autocomplete="off" bind:value={name} use:focus />
      </form>
    {:else}
      <h2>{t("¿Borrar la carpeta «{name}»?", { name: d.from })}</h2>
      <p class="muted">{t("Lo que tiene dentro sigue en tus deseados, sin carpeta.")}</p>
    {/if}
    {#if problem}<p class="bad" role="alert">{problem}</p>{/if}
    <div class="foot">
      {#if d.kind === "move"}<button class="btn text" onclick={() => ask({ kind: "name", from: "", w: d.w })}><Icon name="plus" size={18} />{t("Nueva carpeta")}</button>{/if}
      <button class="btn text" onclick={() => ask(null)}>{t("Cancelar")}</button>
      {#if d.kind === "name"}<button class="btn filled" type="submit" form="folder" disabled={!name.trim()}>{d.from ? t("Cambiar") : t("Crear")}</button>
      {:else if d.kind === "delete"}<button class="btn filled" onclick={() => run(() => wishlist.folder(d.from, ""))}>{t("Borrar")}</button>{/if}
    </div>
  </Modal>
{/if}

<style>
  .bar {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 16px;
    align-items: center;
    justify-content: space-between;
    margin-top: 18px;
  }
  .acts {
    display: flex;
    gap: 4px;
  }
  .bar .chip {
    display: inline-flex;
    gap: 6px;
    align-items: center;
    max-width: 260px;
  }
  .fname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    opacity: 0.75;
  }
  .put.in {
    color: var(--primary);
  }
  h2 {
    font-size: 20px;
    font-weight: 650;
    overflow-wrap: anywhere;
  }
  .pick {
    display: grid;
    gap: 4px;
    max-height: 320px;
    margin-top: 16px;
    overflow-y: auto;
  }
  .row {
    display: flex;
    gap: 12px;
    align-items: center;
    min-height: 44px;
    padding: 8px 14px;
    border-radius: 12px;
    text-align: left;
  }
  .row .fname {
    flex: 1;
  }
  .row.on {
    background: var(--secondary-container);
    color: var(--on-secondary-container);
  }
  :global(html.pi) .row:not(.on):hover {
    background: var(--surface-container-highest);
  }
  form {
    display: grid;
    gap: 6px;
    margin-top: 16px;
  }
  label {
    font-size: 13px;
    color: var(--on-surface-variant);
  }
  form input {
    height: 40px;
    padding: 0 14px;
    border: 1px solid var(--outline-variant);
    border-radius: 12px;
    background: var(--surface-container-low);
    color: var(--on-surface);
    font: inherit;
  }
  .bad {
    margin-top: 12px;
    color: var(--error);
  }
  .foot {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    justify-content: flex-end;
    margin-top: 20px;
  }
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
  .info {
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
