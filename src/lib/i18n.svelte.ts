// Traducciones. La clave es el propio texto en español (así el código se lee
// tal cual); cada idioma tiene su catálogo en src/locales/<código>.json, que
// también usa el backend. Lo que falte en un catálogo sale en español.
//
// Para añadir textos: envuélvelos en t() / tn() y ejecuta
// `python3 scripts/i18n.py check`, que lista lo que falta en cada idioma.

type Plural = Partial<Record<Intl.LDMLPluralRule, string>>;
type Entry = string | Plural;

const loaders = import.meta.glob<{ default: Record<string, Entry> }>("../locales/*.json");

/** Idiomas con catálogo, con su nombre en su propio idioma. */
export const LANGUAGES: { code: string; name: string }[] = [
  { code: "es", name: "Español" },
  { code: "en", name: "English" },
  { code: "pt", name: "Português (Brasil)" },
  { code: "fr", name: "Français" },
  { code: "de", name: "Deutsch" },
  { code: "it", name: "Italiano" },
  { code: "pl", name: "Polski" },
  { code: "ru", name: "Русский" },
  { code: "tr", name: "Türkçe" },
  { code: "zh", name: "中文（简体）" },
  { code: "ja", name: "日本語" },
  { code: "ko", name: "한국어" },
];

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
    const cat = new Intl.PluralRules(i18n.locale).select(n);
    return fill(pick(e, cat) ?? other, params);
  }
  if (n === 1) return fill(pick(i18n.dict[one]) ?? one, params);
  return fill(pick(e) ?? other, params);
}
