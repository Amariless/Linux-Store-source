// Lista de deseados: lo que comparten los corazones y su página.
import { api, on, type Wish, type WishStore } from "./api";

export type Wanted = Pick<Wish, "store" | "id" | "name" | "by" | "icon" | "price">;

class Wishlist {
  list = $state.raw<Wish[]>([]);
  folders = $state.raw<string[]>([]);
  #have = $derived(new Set(this.list.map((w) => `${w.store}:${w.id}`)));
  has = (store: WishStore, id: string) => this.#have.has(`${store}:${id}`);

  /** Pone o quita. Devuelve si queda en la lista. */
  async toggle(w: Wanted): Promise<boolean> {
    const had = this.has(w.store, w.id);
    this.list = had ? await api.wishRemove(w.store, w.id) : await api.wishAdd(w);
    return !had;
  }
  async remove(w: Pick<Wish, "store" | "id">) {
    this.list = await api.wishRemove(w.store, w.id);
  }
  async folder(from: string, to: string) {
    this.folders = await api.wishFolder(from, to);
    this.list = await api.wishes();
  }
  async move(w: Pick<Wish, "store" | "id">, folder: string) {
    this.list = await api.wishMove(w.store, w.id, folder);
  }
  async load() {
    try {
      [this.list, this.folders] = await Promise.all([api.wishes(), api.wishFolders()]);
    } catch {
      /* Se queda la que hubiera. */
    }
  }
  init() {
    this.load();
    on("wishes-changed", () => this.load());
  }
}
export const wishlist = new Wishlist();
