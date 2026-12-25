// Traducciones. La clave es el propio texto en español (así el código se lee
// tal cual); cada idioma tiene su catálogo en src/locales/<código>.json, que
// también usa el backend. Lo que falte en un catálogo sale en español.
//
// Para añadir textos: envuélvelos en t() / tn() y ejecuta
// `python3 scripts/i18n.py check`, que lista lo que falta en cada idioma.
// Para añadir un idioma: `python3 scripts/i18n.py new nl Nederlands` crea el
// archivo; con él traducido y en src/locales, ya sale en la lista.

type Plural = Partial<Record<Intl.LDMLPluralRule, string>>;
type Entry = string | Plural;

const loaders = import.meta.glob<{ default: Record<string, Entry> }>("../locales/*.json");

class I18n {
  locale = $state("es");
  dict = $state.raw<Record<string, Entry>>({});
}
export const i18n = new I18n();

export async function setLocale(code: string) {
  const load = loaders[`../locales/${code}.json`] as (() => Promise<{ default: Record<string, Entry> }>) | undefined;
  i18n.dict = load ? (await load()).default : {};
  i18n.locale = load !== undefined || code === "es" ? code : "es";
  document.documentElement.lang = i18n.locale;
}

function fill(s: string, p?: Record<string, unknown>): string {
  if (!p) return s;
  return s.replace(/\{(\w+)\}/g, (m, k: string) => (k in p ? String(p[k]) : m));
}

function pick(e: Entry | undefined, cat: Intl.LDMLPluralRule = "other"): string | undefined {
  if (e === undefined) return undefined;
  return typeof e === "string" ? e : (e[cat] ?? e.other);
}

// Crear un formateador cuesta mucho más que usarlo, y en una lista hacen falta
// varios por tarjeta: se guardan, uno por idioma y formato.
const kept = new Map<string, Intl.NumberFormat | Intl.PluralRules>();
function keep<T extends Intl.NumberFormat | Intl.PluralRules>(key: string, make: () => T): T {
  let f = kept.get(key) as T | undefined;
  if (!f) kept.set(key, (f = make()));
  return f;
}
/** Un número como se escribe en el idioma de la app. */
export const num = (n: number, o?: Intl.NumberFormatOptions) => keep(i18n.locale + (o ? JSON.stringify(o) : ""), () => new Intl.NumberFormat(i18n.locale, o)).format(n);

/** Marca un texto para traducir sin traducirlo aún (listas de datos que se
 *  traducen al mostrarlas con t()). */
export const tk = (s: string) => s;

/** Texto traducido. `{nombre}` se sustituye por `p.nombre`. */
export function t(s: string, p?: Record<string, unknown>): string {
  return fill(pick(i18n.dict[s]) ?? s, p);
}

/** Con plural: `tn(n, forma singular, forma plural)`, p. ej. «{n} app» / «{n} apps». El catálogo guarda la forma
 *  plural como clave; su valor puede ser un objeto por categoría de plural
 *  (one, few, many, other) para los idiomas que lo necesitan. */
export function tn(n: number, one: string, other: string, p?: Record<string, unknown>): string {
  const params = { n, ...p };
  const e = i18n.dict[other];
  if (e !== undefined && typeof e === "object") {
    const cat = keep(`${i18n.locale}#`, () => new Intl.PluralRules(i18n.locale)).select(n);
    return fill(pick(e, cat) ?? other, params);
  }
  if (n === 1) return fill(pick(i18n.dict[one]) ?? one, params);
  return fill(pick(e) ?? other, params);
}
