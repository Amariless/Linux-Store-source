//! Índice local en SQLite con FTS5: la búsqueda nunca toca la red.

use crate::model::{AppEntry, Rating};
use std::collections::HashMap;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

/// Una app de Flathub, para reconocer paquetes por su `.desktop`.
pub struct FlathubApp {
    id: String,
    /// En minúsculas (solo ASCII, como SQLite).
    name: String,
    grp: String,
}

pub struct Index {
    conn: Connection,
    /// Filas cambiadas desde que se preguntó por última vez (ver `take_dirty`).
    dirty: std::cell::Cell<u64>,
}

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS apps(
  uid TEXT PRIMARY KEY,
  source TEXT NOT NULL,
  id TEXT NOT NULL,
  name TEXT NOT NULL,
  summary TEXT NOT NULL DEFAULT '',
  version TEXT NOT NULL DEFAULT '',
  category TEXT,
  icon TEXT,
  repo TEXT,
  desktop INTEGER NOT NULL DEFAULT 0,
  popularity REAL NOT NULL DEFAULT 0,
  keywords TEXT NOT NULL DEFAULT '',
  appstream_id TEXT,
  extra TEXT,
  -- Grupo: la misma app en varias fuentes comparte grp (ver compute_groups).
  grp TEXT,
  -- Valoración de ESTE paquete en ODRS (ver apply_ratings).
  rating REAL,
  rating_n INTEGER NOT NULL DEFAULT 0,
  rating_key TEXT,
  -- Quién la hace, según su ficha.
  developer TEXT
);
CREATE INDEX IF NOT EXISTS apps_dev ON apps(developer COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS apps_source ON apps(source);
CREATE INDEX IF NOT EXISTS apps_cat ON apps(category, desktop);
CREATE INDEX IF NOT EXISTS apps_asid ON apps(lower(appstream_id));
CREATE INDEX IF NOT EXISTS apps_lname ON apps(lower(name), desktop);
CREATE INDEX IF NOT EXISTS apps_grp ON apps(grp);
-- Valoraciones de ODRS por id de app: votos de 1 a 5 estrellas.
CREATE TABLE IF NOT EXISTS ratings(key TEXT PRIMARY KEY, s1 INTEGER, s2 INTEGER, s3 INTEGER, s4 INTEGER, s5 INTEGER);
-- Paquetes nativos sin AppStream reconocidos por su .desktop: a qué grupo
-- (app de Flathub) pertenecen y con qué .desktop se abren.
CREATE TABLE IF NOT EXISTS links(uid TEXT PRIMARY KEY, source TEXT NOT NULL, grp TEXT, desktop_id TEXT NOT NULL, name TEXT NOT NULL, icon TEXT);
CREATE TABLE IF NOT EXISTS installed(uid TEXT PRIMARY KEY, source TEXT NOT NULL, version TEXT NOT NULL DEFAULT '');
CREATE VIRTUAL TABLE IF NOT EXISTS apps_fts USING fts5(
  name, id, summary, keywords,
  content='apps', content_rowid='rowid',
  tokenize='unicode61 remove_diacritics 2'
);
-- La búsqueda sigue a la tabla fila a fila: el catálogo se guarda por tandas
-- y nunca hace falta rehacer el índice entero.
CREATE TRIGGER IF NOT EXISTS apps_ai AFTER INSERT ON apps BEGIN
  INSERT INTO apps_fts(rowid, name, id, summary, keywords) VALUES(new.rowid, new.name, new.id, new.summary, new.keywords);
END;
CREATE TRIGGER IF NOT EXISTS apps_ad AFTER DELETE ON apps BEGIN
  INSERT INTO apps_fts(apps_fts, rowid, name, id, summary, keywords) VALUES('delete', old.rowid, old.name, old.id, old.summary, old.keywords);
END;
CREATE TRIGGER IF NOT EXISTS apps_au AFTER UPDATE OF name, id, summary, keywords ON apps BEGIN
  INSERT INTO apps_fts(apps_fts, rowid, name, id, summary, keywords) VALUES('delete', old.rowid, old.name, old.id, old.summary, old.keywords);
  INSERT INTO apps_fts(rowid, name, id, summary, keywords) VALUES(new.rowid, new.name, new.id, new.summary, new.keywords);
END;
"#;

/// Lo que ya se ha visto en una importación en curso (por fuente).
const SEEN: &str = "CREATE TEMP TABLE IF NOT EXISTS seen(uid TEXT PRIMARY KEY, source TEXT NOT NULL) WITHOUT ROWID;";

/// Versión del esquema. Si cambia, el índice (que es solo una caché) se
/// reconstruye desde cero.
const SCHEMA_VERSION: i64 = 5;

/// «by:Nombre» busca lo que ha hecho alguien, con su nombre exacto.
pub const BY: &str = "by:";

pub fn uid(source: &str, id: &str) -> String {
    format!("{source}:{id}")
}

/// Palabras que no ayudan a buscar («editor de vídeo», «apps for music»).
const STOPWORDS: &[&str] = &[
    "de", "del", "la", "las", "el", "los", "un", "una", "unos", "unas", "y", "o", "para", "con", "sin", "en", "por", "que", "al", "mi", "the", "of",
    "for", "a", "an", "and", "or", "to", "in", "with", "my",
];

/// Los metadatos están casi siempre en inglés: cada palabra en español busca
/// también su traducción («navegador» encuentra «browser»). Claves sin tildes.
const SYNONYMS: &[(&str, &[&str])] = &[
    ("navegador", &["browser"]),
    ("correo", &["mail", "email"]),
    ("musica", &["music"]),
    ("reproductor", &["player"]),
    ("foto", &["photo"]),
    ("fotos", &["photo"]),
    ("imagen", &["image"]),
    ("imagenes", &["image"]),
    ("dibujo", &["draw", "paint"]),
    ("dibujar", &["draw", "paint"]),
    ("juego", &["game"]),
    ("juegos", &["game"]),
    ("texto", &["text"]),
    ("notas", &["note"]),
    ("calculadora", &["calculator"]),
    ("descargas", &["download"]),
    ("descargar", &["download"]),
    ("descargador", &["download"]),
    ("contrasena", &["password"]),
    ("contrasenas", &["password"]),
    ("mapa", &["map"]),
    ("mapas", &["map"]),
    ("oficina", &["office"]),
    ("ofimatica", &["office"]),
    ("grabar", &["record"]),
    ("grabador", &["record"]),
    ("grabacion", &["record"]),
    ("pantalla", &["screen"]),
    ("captura", &["screenshot", "capture"]),
    ("capturas", &["screenshot", "capture"]),
    ("mensajeria", &["messag", "chat"]),
    ("mensajes", &["messag", "chat"]),
    ("clima", &["weather"]),
    ("tiempo", &["weather", "time"]),
    ("calendario", &["calendar"]),
    ("reloj", &["clock"]),
    ("archivos", &["file"]),
    ("ficheros", &["file"]),
    ("gestor", &["manager"]),
    ("administrador", &["manager"]),
    ("comprimir", &["compress", "archive"]),
    ("escaner", &["scan"]),
    ("impresora", &["print"]),
    ("sonido", &["sound", "audio"]),
    ("emulador", &["emulator"]),
    ("maquina", &["machine"]),
    ("copia", &["backup"]),
    ("copias", &["backup"]),
    ("seguridad", &["security", "backup"]),
    ("red", &["network"]),
    ("traductor", &["translat"]),
    ("diccionario", &["dictionary"]),
    ("libros", &["book", "ebook"]),
    ("libro", &["book", "ebook"]),
    ("lector", &["reader"]),
    ("camara", &["camera", "webcam"]),
    ("fuentes", &["font"]),
    ("codigo", &["code"]),
    ("programacion", &["programming", "develop"]),
    ("datos", &["data"]),
    ("hoja", &["spreadsheet"]),
    ("presentaciones", &["presentation", "slides"]),
    ("tienda", &["store"]),
    ("disco", &["disk"]),
    ("discos", &["disk"]),
    ("sistema", &["system"]),
    ("monitor", &["monitor"]),
    ("chat", &["chat", "messag"]),
];

/// Sin tildes ni diéresis, en minúsculas (para comparar con las listas).
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Grupos de la consulta: uno por palabra, cada uno con la palabra y sus
/// traducciones. Solo tokens alfanuméricos entre comillas, con prefijo: nada
/// de operadores de FTS5 que vengan del usuario.
fn fts_groups(input: &str) -> Vec<String> {
    let tokens: Vec<String> = input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .take(8)
        .map(|t| t.chars().take(64).collect())
        .collect();
    // Si todo son palabras vacías («the», «de»), se buscan tal cual.
    let useful: Vec<&String> = tokens.iter().filter(|t| !STOPWORDS.contains(&fold(t).as_str())).collect();
    let words: Vec<&String> = if useful.is_empty() { tokens.iter().collect() } else { useful };
    words
        .into_iter()
        .map(|t| {
            let mut alts = vec![format!("\"{t}\"*")];
            if let Some((_, syn)) = SYNONYMS.iter().find(|(k, _)| *k == fold(t)) {
                alts.extend(syn.iter().filter(|s| **s != fold(t)).map(|s| format!("\"{s}\"*")));
            }
            if alts.len() == 1 {
                alts.remove(0)
            } else {
                format!("({})", alts.join(" OR "))
            }
        })
        .collect()
}

/// Convierte lo que escribe el usuario en una consulta FTS5 segura que exige
/// todas las palabras (o alguna de sus traducciones).
pub fn fts_query(input: &str) -> Option<String> {
    let g = fts_groups(input);
    (!g.is_empty()).then(|| g.join(" "))
}

/// Como fts_query, pero basta con una palabra: para completar cuando hay
/// pocos resultados que tengan todas.
pub fn fts_query_any(input: &str) -> Option<String> {
    let g = fts_groups(input);
    (g.len() > 1).then(|| g.join(" OR "))
}

const COLS: &str = "a.source, a.id, a.name, a.summary, a.version, a.category, a.icon, a.repo, a.desktop, a.popularity, a.keywords, a.appstream_id, (i.uid IS NOT NULL), a.grp, a.rating, a.rating_n";

fn row_to_entry(r: &rusqlite::Row) -> rusqlite::Result<AppEntry> {
    Ok(AppEntry {
        source: r.get(0)?,
        id: r.get(1)?,
        name: r.get(2)?,
        summary: r.get(3)?,
        version: r.get(4)?,
        category: r.get(5)?,
        icon: r.get(6)?,
        repo: r.get(7)?,
        desktop: r.get::<_, i64>(8)? != 0,
        popularity: r.get(9)?,
        keywords: r.get(10)?,
        appstream_id: r.get(11)?,
        extra: None,
        developer: None,
        installed: r.get::<_, i64>(12)? != 0,
        also: vec![],
        grp: r.get(13)?,
        rating: r.get::<_, Option<f64>>(14)?.map(|x| x as f32),
        rating_n: r.get::<_, Option<i64>>(15)?.unwrap_or(0) as u32,
    })
}

/// Valoración «bayesiana»: la media se acerca a 3 cuando hay pocos votos,
/// así un 5,0 con un solo voto no gana a un 4,3 con mil.
const SCORE: &str = "((COALESCE(a.rating, 0) * a.rating_n + 15.0) / (a.rating_n + 5))";

pub fn score(e: &AppEntry) -> f32 {
    (e.rating.unwrap_or(0.0) * e.rating_n as f32 + 15.0) / (e.rating_n as f32 + 5.0)
}

/// Con votos suficientes para enseñar la nota (3, como en las tarjetas) y por
/// debajo de 3 estrellas.
pub fn poorly_rated(e: &AppEntry) -> bool {
    e.rating_n >= 3 && e.rating.is_some_and(|r| r < 3.0)
}

/// ¿`a` debe representar a la app antes que `b`? Instalado, mejor
/// valorado y, si empatan, nativo antes que Flatpak y este antes que snap.
fn preferred(a: &AppEntry, b: &AppEntry) -> bool {
    let order = |e: &AppEntry| match e.source.as_str() {
        "flatpak" => 2,
        "elementary" => 1,
        "snap" => 0,
        _ => 3,
    };
    (a.installed, score(a), order(a)) > (b.installed, score(b), order(b))
}

/// Una tarjeta por app: la misma app en varias fuentes se junta en la
/// posición de la primera que aparece, representada por el paquete preferido.
pub fn merge_duplicates(list: Vec<AppEntry>) -> Vec<AppEntry> {
    let mut out: Vec<AppEntry> = Vec::with_capacity(list.len());
    let mut pos: std::collections::HashMap<String, usize> = Default::default();
    for mut e in list {
        if let Some(key) = e.grp.clone().or_else(|| e.appstream_id.as_ref().map(|a| a.to_lowercase())) {
            if let Some(&i) = pos.get(&key) {
                let first = &mut out[i];
                if preferred(&e, first) {
                    e.also = std::mem::take(&mut first.also);
                    e.also.push(first.source.clone());
                    std::mem::swap(first, &mut e);
                } else {
                    first.also.push(e.source.clone());
                }
                let src = first.source.clone();
                first.also.retain(|s| *s != src);
                first.also.dedup();
                continue;
            }
            pos.insert(key, out.len());
        }
        out.push(e);
    }
    out
}

impl Index {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        // Hay dos conexiones, la que lee y la que escribe: si coinciden, se espera.
        conn.busy_timeout(std::time::Duration::from_secs(15))?;
        // No se guardan en el archivo: hay que ponerlos cada vez que se abre.
        // Lo temporal, en memoria: el catálogo entero son pocos megas.
        conn.execute_batch("PRAGMA synchronous = NORMAL; PRAGMA temp_store = MEMORY;")?;
        conn.set_prepared_statement_cache_capacity(32);
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v == SCHEMA_VERSION {
            return Ok(Index { conn, dirty: Default::default() });
        }
        if v == 2 {
            // De la 2 a la 3 solo se añaden columnas: no hace falta volver a
            // descargar Flathub. Las fuentes nativas (locales) se releen para
            // guardar el .desktop de cada app.
            conn.execute_batch(
                "ALTER TABLE apps ADD COLUMN rating REAL;
                 ALTER TABLE apps ADD COLUMN rating_n INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE apps ADD COLUMN rating_key TEXT;
                 DELETE FROM meta WHERE key LIKE 'stamp:%';",
            )?;
        } else if !matches!(v, 3 | 4) {
            conn.execute_batch(
                "DROP TABLE IF EXISTS apps_fts; DROP TABLE IF EXISTS apps; DROP TABLE IF EXISTS installed; DROP TABLE IF EXISTS meta; DROP TABLE IF EXISTS ratings; DROP TABLE IF EXISTS links;",
            )?;
        }
        if matches!(v, 2..=4) {
            // De la 4 a la 5, quién hace cada app: se vuelve a leer todo, y
            // mientras tanto vale lo que hay.
            conn.execute_batch("ALTER TABLE apps ADD COLUMN developer TEXT; DELETE FROM meta WHERE key LIKE 'stamp:%' OR key LIKE 'fetched:%';")?;
        }
        conn.execute_batch(SCHEMA)?;
        if v == 2 || v == 3 {
            // Los disparadores exigen que la búsqueda parta al día.
            conn.execute("INSERT INTO apps_fts(apps_fts) VALUES('rebuild')", [])?;
        }
        conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))?;
        Ok(Index { conn, dirty: Default::default() })
    }

    /// ¿Ha cambiado algo desde la última vez que se preguntó?
    pub fn take_dirty(&self) -> bool {
        self.dirty.replace(0) > 0
    }

    fn touched(&self, rows: usize) {
        self.dirty.set(self.dirty.get() + rows as u64);
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        Index { conn, dirty: Default::default() }
    }

    pub fn meta(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_meta(&self, key: &str, value: &str) {
        let _ = self.conn.execute(
            "INSERT INTO meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        );
    }

    pub fn count(&self, source: &str) -> i64 {
        self.conn
            .query_row("SELECT count(*) FROM apps WHERE source=?1", [source], |r| r.get(0))
            .unwrap_or(0)
    }

    /// Empieza a importar el catálogo de una fuente: después, una o más
    /// tandas con `import_batch` y, si llegó entero, `finish_import`.
    pub fn begin_import(&self, source: &str) -> rusqlite::Result<()> {
        self.conn.execute_batch(SEEN)?;
        self.conn.execute("DELETE FROM seen WHERE source=?1", [source])?;
        Ok(())
    }

    /// Guarda una tanda. Cada una es una transacción corta: lo que ya está
    /// guardado se puede ver mientras llega el resto. Solo se escriben las
    /// filas que cambian (en un disco lento, casi todo el coste es escribir).
    pub fn import_batch(&mut self, source: &str, entries: &[AppEntry]) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        let mut n = 0;
        {
            let mut seen = tx.prepare_cached("INSERT OR IGNORE INTO seen(uid, source) VALUES(?1,?2)")?;
            // El grupo inicial es el id AppStream; compute_groups lo afina. En
            // una fila que ya existe no se toca: no hay duplicados a medias.
            let mut st = tx.prepare_cached(
                "INSERT INTO apps(uid,source,id,name,summary,version,category,icon,repo,desktop,popularity,keywords,appstream_id,extra,grp,developer)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,lower(?13),?15)
                 ON CONFLICT(uid) DO UPDATE SET name=excluded.name, summary=excluded.summary, version=excluded.version,
                   category=excluded.category, icon=excluded.icon, repo=excluded.repo, desktop=excluded.desktop,
                   popularity=CASE WHEN excluded.source='flatpak' THEN excluded.popularity ELSE popularity END,
                   keywords=excluded.keywords, appstream_id=excluded.appstream_id, extra=excluded.extra, developer=excluded.developer
                 WHERE (name, summary, version, category, icon, repo, desktop, keywords, appstream_id, extra, developer)
                   IS NOT (excluded.name, excluded.summary, excluded.version, excluded.category, excluded.icon, excluded.repo, excluded.desktop, excluded.keywords, excluded.appstream_id, excluded.extra, excluded.developer)
                   OR (excluded.source='flatpak' AND abs(popularity-excluded.popularity) > 0.002)",
            )?;
            for e in entries {
                let uid = uid(source, &e.id);
                seen.execute([&uid, source])?;
                n += st.execute(params![
                    uid,
                    source,
                    e.id,
                    e.name,
                    e.summary,
                    e.version,
                    e.category,
                    e.icon,
                    e.repo,
                    e.desktop as i64,
                    e.popularity,
                    e.keywords,
                    e.appstream_id,
                    e.extra,
                    e.developer.as_deref().map(str::trim).filter(|d| !d.is_empty()),
                ])?;
            }
        }
        tx.commit()?;
        self.touched(n);
        Ok(())
    }

    /// Añade apps encontradas en la tienda de una fuente, sin tocar el resto.
    pub fn add_found(&mut self, source: &str, entries: &[AppEntry]) -> rusqlite::Result<()> {
        self.conn.execute_batch(SEEN)?;
        self.import_batch(source, entries)?;
        self.compute_groups();
        Ok(())
    }

    /// El catálogo ha llegado entero: se quita lo que ya no está en él.
    pub fn finish_import(&mut self, source: &str) -> rusqlite::Result<()> {
        let n = self.conn.execute(
            "DELETE FROM apps WHERE source=?1 AND COALESCE(repo, '')<>'local' AND uid NOT IN (SELECT uid FROM seen WHERE source=?1)",
            [source],
        )?;
        self.conn.execute("DELETE FROM seen WHERE source=?1", [source])?;
        self.touched(n);
        Ok(())
    }

    /// Sustituye el catálogo entero de una fuente de una vez.
    pub fn replace_source(&mut self, source: &str, entries: &[AppEntry]) -> rusqlite::Result<()> {
        self.begin_import(source)?;
        self.import_batch(source, entries)?;
        self.finish_import(source)?;
        self.compute_groups();
        Ok(())
    }

    /// Versión instalada de un paquete (None si no está instalado).
    pub fn installed_version(&self, source: &str, id: &str) -> Option<String> {
        self.conn
            .query_row("SELECT version FROM installed WHERE uid=?1", [uid(source, id)], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn replace_installed(&mut self, source: &str, items: &[(String, String)]) -> rusqlite::Result<()> {
        let mut old: Vec<(String, String)> = self
            .conn
            .prepare_cached("SELECT uid, version FROM installed WHERE source=?1")?
            .query_map([source], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let mut new: Vec<(String, String)> = items.iter().map(|(id, v)| (uid(source, id), v.clone())).collect();
        old.sort();
        new.sort();
        new.dedup_by(|a, b| a.0 == b.0);
        if old == new {
            return Ok(());
        }
        self.touched(1);
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM installed WHERE source=?1", [source])?;
        {
            let mut st = tx.prepare("INSERT OR REPLACE INTO installed(uid,source,version) VALUES(?1,?2,?3)")?;
            for (id, ver) in items {
                st.execute(params![uid(source, id), source, ver])?;
            }
        }
        tx.commit()
    }

    pub fn get(&self, source: &str, id: &str) -> Option<AppEntry> {
        let sql = format!("SELECT {COLS}, a.extra FROM apps a LEFT JOIN installed i ON i.uid=a.uid WHERE a.uid=?1");
        self.conn
            .prepare_cached(&sql)
            .and_then(|mut st| {
                st.query_row([uid(source, id)], |r| {
                    let mut e = row_to_entry(r)?;
                    e.extra = r.get(16)?;
                    Ok(e)
                })
                .optional()
            })
            .ok()
            .flatten()
    }

    /// Búsqueda. `sources` vacío = todas.
    pub fn search(&self, query: &str, sources: &[String], limit: usize) -> rusqlite::Result<Vec<AppEntry>> {
        if let Some(who) = query.trim().strip_prefix(BY) {
            return self.by(who, sources, limit);
        }
        let Some(q) = fts_query(query) else { return Ok(vec![]) };
        let mut rows = self.search_rows(&q, query, sources, limit)?;
        // Con pocas apps que tengan todas las palabras, se completa con las que
        // tienen alguna (bm25 deja primero las que tienen más).
        if rows.iter().filter(|e| e.desktop).count() < 12 {
            if let Some(any) = fts_query_any(query) {
                let seen: std::collections::HashSet<String> = rows.iter().map(|e| uid(&e.source, &e.id)).collect();
                let more = self.search_rows(&any, query, sources, limit)?;
                rows.extend(more.into_iter().filter(|e| !seen.contains(&uid(&e.source, &e.id))));
                rows.truncate(limit);
            }
        }
        Ok(merge_duplicates(rows))
    }

    /// Lo que ha hecho alguien, en todas las fuentes.
    fn by(&self, who: &str, sources: &[String], limit: usize) -> rusqlite::Result<Vec<AppEntry>> {
        let src_filter = source_filter(sources);
        let sql = format!(
            "SELECT {COLS} FROM apps a LEFT JOIN installed i ON i.uid=a.uid
             WHERE a.developer=?1 COLLATE NOCASE {src_filter}
             ORDER BY a.desktop DESC, a.popularity DESC, a.name COLLATE NOCASE LIMIT ?2"
        );
        let rows = self.conn.prepare_cached(&sql)?.query_map(params![who.trim(), limit as i64], row_to_entry)?.collect::<rusqlite::Result<_>>()?;
        Ok(merge_duplicates(rows))
    }

    /// Cuántas apps ha hecho: la misma en dos fuentes cuenta una vez.
    pub fn count_by(&self, who: &str) -> usize {
        self.conn
            .query_row("SELECT count(DISTINCT COALESCE(grp, uid)) FROM apps WHERE developer=?1 COLLATE NOCASE", [who.trim()], |r| r.get::<_, i64>(0))
            .map_or(0, |n| n as usize)
    }

    fn search_rows(&self, q: &str, query: &str, sources: &[String], limit: usize) -> rusqlite::Result<Vec<AppEntry>> {
        let lower = query.trim().to_lowercase();
        let src_filter = source_filter(sources);
        // bm25: menor es mejor. Se premia que sea app de escritorio, la
        // popularidad y que el nombre coincida exacto.
        let sql = format!(
            "SELECT {COLS} FROM apps_fts f JOIN apps a ON a.rowid=f.rowid LEFT JOIN installed i ON i.uid=a.uid
             WHERE apps_fts MATCH ?1 {src_filter}
             ORDER BY (bm25(apps_fts, 10.0, 6.0, 1.0, 2.0)
                       - a.desktop * 4.0 - a.popularity * 3.0
                       - (CASE WHEN lower(a.name)=?2 OR lower(a.id)=?2 THEN 20.0 ELSE 0 END))
             LIMIT ?3"
        );
        self.conn.prepare_cached(&sql)?.query_map(params![q, lower, limit as i64], row_to_entry)?.collect()
    }

    /// Apps de escritorio para Explorar, por categoría (o todas) y popularidad.
    /// Una fila por app: si está en varias fuentes gana la instalada y, si no,
    /// el repositorio nativo; las demás van en `also`.
    pub fn browse(&self, category: Option<&str>, sources: &[String], limit: usize, offset: usize) -> rusqlite::Result<Vec<AppEntry>> {
        self.browse_sorted(category, sources, limit, offset, "popular")
    }

    /// Como browse, con orden: "popular", "rating" (mejor valoradas, con la
    /// media corregida por número de votos) o "name".
    pub fn browse_sorted(&self, category: Option<&str>, sources: &[String], limit: usize, offset: usize, order: &str) -> rusqlite::Result<Vec<AppEntry>> {
        let src_filter = source_filter(sources);
        // Valores fijos: nunca se interpola texto del frontend.
        let order_by = match order {
            "rating" => "((COALESCE(a.rating, 0) * a.rating_n + 15.0) / (a.rating_n + 5)) DESC, a.pop DESC",
            "name" => "a.name COLLATE NOCASE",
            _ => "a.pop DESC, a.bare, a.name COLLATE NOCASE",
        };
        // Primero se ordena solo con lo que hace falta para ordenar y al final se
        // leen enteras las filas pedidas: con todas enteras tardaba el doble, y es
        // lo primero que espera la portada.
        let sql = format!(
            "WITH r AS (
               SELECT a.rowid AS n, a.name, a.icon IS NULL AS bare, a.rating, a.rating_n,
                 ROW_NUMBER() OVER w AS rn,
                 group_concat(a.source, ',') OVER (PARTITION BY COALESCE(a.grp, a.uid)) AS srcs,
                 max(i.uid IS NOT NULL) OVER (PARTITION BY COALESCE(a.grp, a.uid)) AS any_inst,
                 max(a.popularity) OVER (PARTITION BY COALESCE(a.grp, a.uid)) AS pop
               FROM apps a LEFT JOIN installed i ON i.uid=a.uid
               WHERE a.desktop=1 AND (?1 IS NULL OR a.category=?1) {src_filter}
               -- Paquete que representa a la app (y el que se abre): el
               -- instalado; si no, el mejor valorado; si empatan, el nativo.
               WINDOW w AS (PARTITION BY COALESCE(a.grp, a.uid)
                            ORDER BY (i.uid IS NULL), {SCORE} DESC, (CASE a.source WHEN 'flatpak' THEN 1 WHEN 'elementary' THEN 2 WHEN 'snap' THEN 3 ELSE 0 END), a.uid)
             ),
             p AS (
               SELECT a.*, ROW_NUMBER() OVER () AS place
               FROM (SELECT * FROM r a WHERE a.rn=1 ORDER BY {order_by} LIMIT ?2 OFFSET ?3) a
             )
             SELECT a.source, a.id, a.name, a.summary, a.version, a.category, a.icon, a.repo, a.desktop, p.pop, a.keywords, a.appstream_id, p.any_inst, a.grp, a.rating, a.rating_n, p.srcs
             FROM p JOIN apps a ON a.rowid=p.n
             ORDER BY p.place"
        );
        self.conn.prepare_cached(&sql)?.query_map(params![category, limit as i64, offset as i64], |r| {
            let mut e = row_to_entry(r)?;
            let srcs: String = r.get(16)?;
            e.also = srcs.split(',').filter(|s| *s != e.source).map(String::from).collect();
            e.also.dedup();
            Ok(e)
        })?
        .collect()
    }

    /// ¿Esta URL es el icono de alguna entrada del catálogo?
    pub fn has_icon(&self, url: &str) -> bool {
        self.conn
            .query_row("SELECT 1 FROM apps WHERE icon=?1 LIMIT 1", [url], |_| Ok(()))
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    /// Agrupa la misma app entre fuentes:
    /// 1. mismo id AppStream (org.mozilla.firefox en pacman y en Flathub);
    /// 2. si no, mismo nombre exacto con UNA sola app de escritorio de Flathub
    ///    con ese nombre, y además el nombre del paquete coincide con un trozo
    ///    del id de Flathub (`discord` ↔ `com.discordapp.Discord`). Así
    ///    «Music» de Pantheon no se confunde con GNOME Music.
    ///
    /// Después las fuentes nativas toman la popularidad de Flathub.
    pub fn compute_groups(&self) {
        let _ = self.conn.execute_batch(
            "UPDATE apps SET grp = lower(appstream_id) WHERE grp IS NOT lower(appstream_id);",
        );
        let candidates: Vec<(String, String, String)> = self
            .conn
            .prepare(
                "SELECT a.uid, a.id, (SELECT lower(f.appstream_id) FROM apps f
                     WHERE f.source='flatpak' AND f.desktop=1 AND lower(f.name)=lower(a.name))
                 FROM apps a
                 WHERE a.source<>'flatpak' AND a.desktop=1
                   AND NOT EXISTS (SELECT 1 FROM apps f WHERE f.source='flatpak' AND f.grp=a.grp)
                   AND (SELECT count(*) FROM apps f WHERE f.source='flatpak' AND f.desktop=1 AND lower(f.name)=lower(a.name)) = 1",
            )
            .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
            .unwrap_or_default();
        if let Ok(tx) = self.conn.unchecked_transaction() {
            for (uid, pkg, fid) in candidates {
                if same_package(&pkg, &fid) {
                    let _ = tx.execute("UPDATE apps SET grp=?1 WHERE uid=?2", params![fid, uid]);
                }
            }
            let _ = tx.commit();
        }
        // Paquetes reconocidos por su .desktop: entran en el grupo de su app de
        // Flathub y toman de ella nombre, resumen, icono y categoría (un
        // `brave-bin` sin AppStream se ve como «Brave»).
        let _ = self.conn.execute_batch(
            "UPDATE apps SET grp = (SELECT l.grp FROM links l WHERE l.uid = apps.uid)
             WHERE appstream_id IS NULL AND uid IN (SELECT uid FROM links WHERE grp IS NOT NULL);",
        );
        let borrowed = self
            .conn
            .execute(
                "UPDATE apps SET (desktop, name, summary, icon, category) =
                   (SELECT 1, f.name, f.summary, COALESCE(apps.icon, f.icon), f.category FROM apps f
                    WHERE f.source='flatpak' AND f.grp=apps.grp LIMIT 1)
                 WHERE source<>'flatpak' AND appstream_id IS NULL
                   AND uid IN (SELECT uid FROM links WHERE grp IS NOT NULL)
                   AND EXISTS (SELECT 1 FROM apps f WHERE f.source='flatpak' AND f.grp=apps.grp)
                   AND NOT EXISTS (SELECT 1 FROM apps f WHERE f.source='flatpak' AND f.grp=apps.grp
                       AND apps.desktop=1 AND f.name=apps.name AND f.summary=apps.summary
                       AND COALESCE(apps.icon, f.icon) IS apps.icon AND f.category IS apps.category)",
                [],
            )
            .unwrap_or(0);
        // Sin app de Flathub: nombre e icono de su propio .desktop.
        let own = self
            .conn
            .execute(
                "UPDATE apps SET (desktop, name, icon) =
                   (SELECT 1, l.name, COALESCE(apps.icon, l.icon) FROM links l WHERE l.uid=apps.uid)
                 WHERE appstream_id IS NULL AND grp IS NULL
                   AND uid IN (SELECT uid FROM links WHERE grp IS NULL)
                   AND NOT EXISTS (SELECT 1 FROM links l WHERE l.uid=apps.uid AND apps.desktop=1
                       AND apps.name=l.name AND COALESCE(apps.icon, l.icon) IS apps.icon)",
                [],
            )
            .unwrap_or(0);
        self.touched(borrowed + own);
        // DEP-11 no siempre trae un icono que se pueda bajar: el de Flathub.
        let icons = self
            .conn
            .execute(
                "UPDATE apps SET icon = (SELECT f.icon FROM apps f WHERE f.source='flatpak' AND f.grp=apps.grp AND f.icon IS NOT NULL LIMIT 1)
                 WHERE source<>'flatpak' AND icon IS NULL AND grp IN (SELECT grp FROM apps WHERE source='flatpak' AND icon IS NOT NULL)",
                [],
            )
            .unwrap_or(0);
        self.touched(icons);
        let _ = self.conn.execute_batch(
            "UPDATE apps SET popularity = COALESCE((SELECT max(b.popularity) FROM apps b
                 WHERE b.source='flatpak' AND b.grp=apps.grp), 0)
             WHERE source<>'flatpak' AND grp IS NOT NULL
               AND popularity IS NOT COALESCE((SELECT max(b.popularity) FROM apps b WHERE b.source='flatpak' AND b.grp=apps.grp), 0);",
        );
        self.apply_ratings();
    }

    /// Sustituye las valoraciones de ODRS y las vuelve a asignar.
    pub fn replace_ratings(&mut self, items: &[(String, [u32; 5])]) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM ratings", [])?;
        {
            let mut st = tx.prepare("INSERT OR REPLACE INTO ratings(key,s1,s2,s3,s4,s5) VALUES(?1,?2,?3,?4,?5,?6)")?;
            for (k, s) in items {
                st.execute(params![k, s[0], s[1], s[2], s[3], s[4]])?;
            }
        }
        tx.commit()?;
        self.apply_ratings();
        Ok(())
    }

    /// Valoración asignada a un paquete y el id de ODRS del que sale.
    pub fn package_rating(&self, source: &str, id: &str) -> Option<Rating> {
        let key: String = self
            .conn
            .query_row("SELECT rating_key FROM apps WHERE uid=?1", [uid(source, id)], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
            .flatten()?;
        self.rating(&key)
    }

    /// Valoración de un id de ODRS (None si nadie la ha valorado).
    pub fn rating(&self, key: &str) -> Option<Rating> {
        self.conn
            .query_row("SELECT s1,s2,s3,s4,s5 FROM ratings WHERE key=?1", [key], |r| {
                Ok([r.get::<_, u32>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?])
            })
            .optional()
            .ok()
            .flatten()
            .and_then(|s| Rating::from_stars(key, s))
    }

    /// Cada paquete toma la valoración de su propio id en ODRS: el de Flatpak
    /// (`com.discordapp.Discord`) o el del paquete de la distro
    /// (`discord.desktop`). Así se puede comparar qué paquete gusta más.
    pub fn apply_ratings(&self) {
        let mut all: HashMap<String, [u32; 5]> = HashMap::new();
        if let Ok(mut st) = self.conn.prepare("SELECT key,s1,s2,s3,s4,s5 FROM ratings") {
            if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?]))) {
                all.extend(rows.flatten());
            }
        }
        // (uid, fuente, id, id AppStream, .desktop propio y enlazado, valoración puesta)
        type Row = (String, String, String, Option<String>, Option<String>, Option<String>, Option<String>, u32);
        let rows: Vec<Row> = self
            .conn
            .prepare(
                "SELECT uid, source, id, appstream_id, CASE WHEN json_valid(extra) THEN json_extract(extra, '$.launchable') END,
                   (SELECT l.desktop_id FROM links l WHERE l.uid=apps.uid), rating_key, rating_n FROM apps WHERE desktop=1",
            )
            .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))?.collect())
            .unwrap_or_default();
        // Flathub y ODRS no siempre coinciden en mayúsculas
        // (`org.mozilla.firefox` frente a `org.mozilla.Firefox`). Para Flatpak
        // se acepta cualquier variante; para la distro no, porque su id
        // AppStream en minúsculas acabaría tomando los votos de Flatpak.
        let mut lower: HashMap<String, &str> = HashMap::new();
        for (k, s) in &all {
            let t: u32 = s.iter().sum();
            let e = lower.entry(k.to_lowercase()).or_insert(k.as_str());
            if all.get(*e).map(|x| x.iter().sum::<u32>()).unwrap_or(0) < t {
                *e = k.as_str();
            }
        }
        let Ok(tx) = self.conn.unchecked_transaction() else { return };
        let mut n = 0;
        for (uid, source, id, asid, launchable, link, old_key, old_n) in rows {
            let mut keys = rating_keys(&source, &id, asid.as_deref(), launchable.as_deref(), link.as_deref());
            if crate::model::is_flatpak(&source) {
                for k in [id.to_lowercase(), format!("{}.desktop", id.to_lowercase())] {
                    if let Some(real) = lower.get(&k) {
                        keys.push(real.to_string());
                    }
                }
            }
            let best = keys
                .iter()
                .filter_map(|k| all.get(k).and_then(|s| Rating::from_stars(k, *s)))
                .max_by_key(|r| r.total);
            if best.as_ref().map(|r| (r.key.as_str(), r.total)) == old_key.as_deref().map(|k| (k, old_n)) {
                continue;
            }
            n += tx
                .execute(
                    "UPDATE apps SET rating=?1, rating_n=?2, rating_key=?3 WHERE uid=?4",
                    params![best.as_ref().map(|r| r.average as f64), best.as_ref().map_or(0, |r| r.total), best.as_ref().map(|r| &r.key), uid],
                )
                .unwrap_or(0);
        }
        let _ = tx.commit();
        self.touched(n);
    }

    /// App de Flathub que corresponde a un paquete nativo, según sus
    /// `.desktop`. Devuelve su grupo y lo fuerte que es la coincidencia
    /// (0: mismo id; 1: mismo nombre; 2: el nombre empieza igual, como
    /// «osu!lazer» y «osu!»). Los nombres solo cuentan si el paquete o el
    /// .desktop se parecen al id de Flathub, y solo si hay una candidata.
    /// `flathub`: lo que da `flathub_apps`, leído una vez para todos.
    pub fn flathub_match(flathub: &[FlathubApp], pkg: &str, apps: &[crate::desktop::DesktopApp]) -> Option<(String, u8)> {
        let mut best: Option<(String, u8)> = None;
        for d in apps {
            let stem = d.id.strip_suffix(".desktop").unwrap_or(&d.id);
            if let Some(f) = flathub.iter().find(|f| f.id.eq_ignore_ascii_case(stem)) {
                return Some((f.grp.clone(), 0));
            }
            let name = d.name.to_ascii_lowercase();
            let same = |f: &&FlathubApp| f.name == name;
            let starts = |f: &&FlathubApp| f.name.chars().nth(2).is_some() && name.starts_with(&f.name);
            for (rank, fits) in [(1u8, &same as &dyn Fn(&&FlathubApp) -> bool), (2, &starts)] {
                let mut c = flathub.iter().filter(|f| fits(f) && related_names(pkg, stem, &f.id));
                if let (Some(f), None) = (c.next(), c.next()) {
                    if best.as_ref().is_none_or(|(_, r)| rank < *r) {
                        best = Some((f.grp.clone(), rank));
                    }
                }
            }
        }
        best
    }

    /// Las apps de Flathub con las que se puede emparejar un paquete.
    pub fn flathub_apps(&self) -> Vec<FlathubApp> {
        self.conn
            .prepare("SELECT id, name, grp FROM apps WHERE source='flatpak' AND desktop=1 AND grp IS NOT NULL")
            .and_then(|mut st| st.query_map([], |r| Ok(FlathubApp { id: r.get(0)?, name: r.get::<_, String>(1)?.to_ascii_lowercase(), grp: r.get(2)? }))?.collect())
            .unwrap_or_default()
    }

    /// Sustituye los enlaces por .desktop de una fuente y sus apps instaladas
    /// fuera de los repositorios (AUR o locales, `repo = 'local'`). Si nada
    /// ha cambiado no toca el índice.
    pub fn replace_links(&mut self, source: &str, local: &[AppEntry], links: &[Link]) -> rusqlite::Result<()> {
        let mut old_links: Vec<Link> = self
            .conn
            .prepare("SELECT uid, grp, desktop_id, name, icon FROM links WHERE source=?1")?
            .query_map([source], |r| Ok(Link { id: r.get::<_, String>(0)?, grp: r.get(1)?, desktop_id: r.get(2)?, name: r.get(3)?, icon: r.get(4)? }))?
            .collect::<Result<_, _>>()?;
        let mut new_links: Vec<Link> = links.iter().map(|l| Link { id: uid(source, &l.id), ..l.clone() }).collect();
        old_links.sort();
        new_links.sort();
        // De las apps de fuera de los repos basta con paquete y versión: su
        // nombre e icono ya están en los enlaces (y el nombre guardado puede
        // ser el de Flathub).
        let mut old_local: Vec<(String, String)> = self
            .conn
            .prepare("SELECT id, version FROM apps WHERE source=?1 AND repo='local'")?
            .query_map([source], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let mut new_local: Vec<_> = local.iter().map(|e| (e.id.clone(), e.version.clone())).collect();
        old_local.sort();
        new_local.sort();
        if old_links == new_links && old_local == new_local {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM apps WHERE source=?1 AND repo='local'", [source])?;
        {
            let mut st = tx.prepare(
                "INSERT OR IGNORE INTO apps(uid,source,id,name,summary,version,category,icon,repo,desktop,keywords)
                 VALUES(?1,?2,?3,?4,?5,?6,NULL,?7,'local',1,'')",
            )?;
            for e in local {
                st.execute(params![uid(source, &e.id), source, e.id, e.name, e.summary, e.version, e.icon])?;
            }
        }
        tx.execute("DELETE FROM links WHERE source=?1", [source])?;
        {
            let mut st = tx.prepare("INSERT OR REPLACE INTO links(uid,source,grp,desktop_id,name,icon) VALUES(?1,?2,?3,?4,?5,?6)")?;
            for l in &new_links {
                st.execute(params![l.id, source, l.grp, l.desktop_id, l.name, l.icon])?;
            }
        }
        tx.commit()?;
        self.touched(1);
        self.compute_groups();
        Ok(())
    }

    /// `.desktop` con el que se abre un paquete reconocido por su .desktop.
    pub fn link_desktop(&self, source: &str, id: &str) -> Option<String> {
        self.conn
            .prepare_cached("SELECT desktop_id FROM links WHERE uid=?1")
            .and_then(|mut st| st.query_row([uid(source, id)], |r| r.get(0)).optional())
            .ok()
            .flatten()
    }

    /// Nombre bonito, icono y resumen para listar instaladas.
    pub fn display(&self, source: &str, id: &str) -> Option<(String, Option<String>, String)> {
        self.conn
            .query_row("SELECT name, icon, summary FROM apps WHERE uid=?1", [uid(source, id)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()
            .ok()
            .flatten()
    }

    /// Apps de una lista de ids de Flathub, en ese orden y representadas por su
    /// paquete preferido (como en Explorar). Salta las que no están.
    pub fn by_flathub_ids(&self, ids: &[String], sources: &[String]) -> Vec<AppEntry> {
        ids.iter()
            .filter_map(|id| {
                let e = self.get("flatpak", id).filter(|e| e.desktop)?;
                let mut all = match &e.grp {
                    Some(g) => self.alternatives(g, &uid("flatpak", id)),
                    None => vec![],
                };
                all.insert(0, AppEntry { extra: None, ..e });
                all.retain(|a| sources.is_empty() || sources.contains(&a.source));
                merge_duplicates(all).into_iter().next()
            })
            .collect()
    }

    /// La misma app (mismo grupo) en otras fuentes.
    pub fn alternatives(&self, grp: &str, except_uid: &str) -> Vec<AppEntry> {
        let sql = format!("SELECT {COLS} FROM apps a LEFT JOIN installed i ON i.uid=a.uid WHERE a.grp=?1 AND a.uid<>?2 LIMIT 5");
        let Ok(mut st) = self.conn.prepare(&sql) else { return vec![] };
        st.query_map(params![grp, except_uid], row_to_entry)
            .map(|it| it.flatten().collect())
            .unwrap_or_default()
    }
}

/// Ids con los que ODRS puede guardar las reseñas de un paquete, en orden.
/// Flatpak: su app-id. Distro: el id AppStream, su archivo .desktop
/// (launchable) y `<paquete>.desktop`. ODRS distingue mayúsculas: así
/// `org.mozilla.Firefox` (Flatpak) no se mezcla con `firefox.desktop` (distro).
/// `link`: el .desktop con el que se reconoció un paquete sin AppStream.
pub fn rating_keys(source: &str, id: &str, asid: Option<&str>, launchable: Option<&str>, link: Option<&str>) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let mut add = |k: String| {
        if !k.is_empty() && !v.contains(&k) {
            v.push(k);
        }
    };
    if crate::model::is_flatpak(source) {
        add(id.to_string());
        add(format!("{id}.desktop"));
    } else if source == "snap" {
        // `io.snapcraft.nombre-id`: solo los votos del propio snap.
        launchable.into_iter().for_each(|l| add(l.to_string()));
    } else {
        if let Some(a) = asid {
            add(a.to_string());
            add(format!("{a}.desktop"));
        }
        if let Some(l) = launchable {
            add(l.to_string());
        }
        if let Some(l) = link {
            add(l.to_string());
        }
        add(format!("{id}.desktop"));
    }
    v
}

/// Paquete nativo reconocido por su `.desktop`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Link {
    /// Id del paquete (en el índice, su uid).
    pub id: String,
    /// Grupo de su app de Flathub, si la tiene.
    pub grp: Option<String>,
    pub desktop_id: String,
    pub name: String,
    pub icon: Option<String>,
}

/// El paquete o el .desktop se parecen al id de Flathub: mismo nombre
/// (`same_package`) o su primera palabra es una parte del id (`osu-lazer-bin`
/// y `sh.ppy.osu`, `brave-browser` y `com.brave.Browser`).
fn related_names(pkg: &str, stem: &str, fid: &str) -> bool {
    let norm = |s: &str| s.to_lowercase().replace(['-', '_'], "");
    let first = |s: &str| s.split(['-', '_', '.']).next().map(norm).filter(|w| w.len() >= 3);
    same_package(pkg, fid)
        || same_package(stem, fid)
        || [first(pkg), first(stem)].into_iter().flatten().any(|w| fid.split('.').skip(1).any(|seg| norm(seg) == w))
}

/// ¿El paquete nativo `pkg` es el mismo que el id de Flathub `fid`? Se quitan
/// sufijos de empaquetado (-qt, -bin, -desktop…) y se compara con cada trozo
/// del id, sin guiones ni guiones bajos.
fn same_package(pkg: &str, fid: &str) -> bool {
    let norm = |s: &str| s.to_lowercase().replace(['-', '_'], "");
    let mut p = pkg.to_lowercase();
    for suf in ["-qt", "-qt5", "-qt6", "-gtk", "-gtk3", "-bin", "-desktop", "-app"] {
        if let Some(x) = p.strip_suffix(suf) {
            p = x.to_string();
            break;
        }
    }
    let p = norm(&p);
    !p.is_empty() && fid.split('.').skip(1).any(|seg| norm(seg) == p)
}

/// Filtro por fuentes. Solo se aceptan nombres de fuente conocidos, así que
/// interpolarlos es seguro (no viene texto libre).
fn source_filter(sources: &[String]) -> String {
    let valid: Vec<&str> = sources
        .iter()
        .filter_map(|s| crate::model::SourceKind::parse(s).map(|k| k.as_str()))
        .collect();
    if sources == ["-"] {
        // Todas quitadas en Ajustes: nada que enseñar (ver AppState::shown).
        "AND 0".into()
    } else if valid.is_empty() {
        String::new()
    } else {
        format!("AND a.source IN ({})", valid.iter().map(|s| format!("'{s}'")).collect::<Vec<_>>().join(","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// En Linux Mint la interfaz se quedaba esperando mientras se guardaban
    /// 90.000 paquetes, y Explorar decía que no había apps.
    #[test]
    fn se_puede_leer_mientras_se_importa() {
        let dir = std::env::temp_dir().join(format!("ls-index-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("i.sqlite");
        let _ = std::fs::remove_file(&path);
        let reader = Index::open(&path).unwrap();
        let mut writer = Index::open(&path).unwrap();
        let app = |id: &str, name: &str| AppEntry { source: "flatpak".into(), id: id.into(), name: name.into(), desktop: true, appstream_id: Some(id.into()), ..Default::default() };
        writer.begin_import("flatpak").unwrap();
        writer.import_batch("flatpak", &[app("org.a.Uno", "Uno"), app("org.a.Viejo", "Viejo")]).unwrap();
        // La primera tanda ya se ve y se puede buscar, sin terminar la carga.
        assert_eq!(reader.browse(None, &[], 10, 0).unwrap().len(), 2);
        assert_eq!(reader.search("uno", &[], 10).unwrap().len(), 1);
        // Con una escritura a medias, leer no espera.
        writer.conn.execute_batch("BEGIN IMMEDIATE; UPDATE apps SET name='x'").unwrap();
        let t0 = std::time::Instant::now();
        assert_eq!(reader.browse(None, &[], 10, 0).unwrap().len(), 2);
        assert!(t0.elapsed() < std::time::Duration::from_secs(1));
        writer.conn.execute_batch("ROLLBACK").unwrap();
        writer.finish_import("flatpak").unwrap();
        assert!(writer.take_dirty());
        // Importar lo mismo no escribe nada; lo que ya no está, se quita.
        writer.begin_import("flatpak").unwrap();
        writer.import_batch("flatpak", &[app("org.a.Uno", "Uno"), app("org.a.Viejo", "Viejo")]).unwrap();
        writer.finish_import("flatpak").unwrap();
        assert!(!writer.take_dirty(), "sin cambios no se toca el disco");
        writer.begin_import("flatpak").unwrap();
        writer.import_batch("flatpak", &[app("org.a.Uno", "Renombrada")]).unwrap();
        writer.finish_import("flatpak").unwrap();
        assert_eq!(reader.count("flatpak"), 1);
        assert_eq!(reader.search("uno", &[], 10).unwrap().len(), 1, "por su id");
        assert_eq!(reader.search("renombrada", &[], 10).unwrap().len(), 1);
        assert_eq!(reader.search("viejo", &[], 10).unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lo_de_un_autor() {
        let by = |source: &str, id: &str, name: &str, who: &str| AppEntry { source: source.into(), id: id.into(), name: name.into(), desktop: true, appstream_id: Some(id.into()), developer: Some(who.into()), ..Default::default() };
        let mut ix = Index::memory();
        ix.replace_source("flatpak", &[by("flatpak", "org.a.Uno", "Uno", "Ana"), by("flatpak", "org.a.Dos", "Dos", "ana"), by("flatpak", "org.b.Tres", "Tres", "Ana María")]).unwrap();
        ix.replace_source("pacman", &[by("pacman", "org.a.Uno", "Uno", "Ana")]).unwrap();
        ix.compute_groups();
        // La misma app en dos tiendas es una, y «Ana» no es «Ana María».
        assert_eq!(ix.count_by("Ana"), 2);
        let mut names: Vec<_> = ix.search("by:Ana", &[], 50).unwrap().into_iter().map(|e| e.name).collect();
        names.sort();
        assert_eq!(names, ["Dos", "Uno"]);
        assert!(ix.search("by:%", &[], 50).unwrap().is_empty());
        assert_eq!(ix.count_by(""), 0);
    }

    /// Un catálogo de la 1.5.0 se conserva y solo se vuelve a leer.
    #[test]
    fn de_la_4_a_la_5() {
        let dir = std::env::temp_dir().join(format!("ls-index5-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("i.sqlite");
        let _ = std::fs::remove_file(&path);
        {
            let old = SCHEMA
                .replace("rating_key TEXT,\n  -- Quién la hace, según su ficha.\n  developer TEXT\n", "rating_key TEXT\n")
                .replace("CREATE INDEX IF NOT EXISTS apps_dev ON apps(developer COLLATE NOCASE);\n", "");
            assert!(!old.contains("developer"));
            let c = Connection::open(&path).unwrap();
            c.execute_batch(&old).unwrap();
            c.execute_batch(
                "INSERT INTO apps(uid, source, id, name, desktop) VALUES('pacman:gimp', 'pacman', 'gimp', 'GIMP', 1);
                 INSERT INTO meta VALUES('stamp:pacman', 'x'), ('otra', 'y');
                 PRAGMA user_version = 4;",
            )
            .unwrap();
        }
        let ix = Index::open(&path).unwrap();
        assert_eq!(ix.search("gimp", &[], 10).unwrap().len(), 1);
        assert_eq!((ix.meta("stamp:pacman"), ix.meta("otra")), (None, Some("y".into())));
        assert_eq!(ix.count_by("Ana"), 0);
        drop(ix);
        assert_eq!(Index::open(&path).unwrap().count("pacman"), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn e(id: &str, name: &str, summary: &str, desktop: bool) -> AppEntry {
        AppEntry {
            source: "pacman".into(),
            id: id.into(),
            name: name.into(),
            summary: summary.into(),
            desktop,
            category: desktop.then(|| "Graphics".to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn fts_query_es_segura() {
        assert_eq!(fts_query("gimp").unwrap(), "\"gimp\"*");
        assert_eq!(fts_query("  foto  editor ").unwrap(), "(\"foto\"* OR \"photo\"*) \"editor\"*");
        // Operadores y comillas de FTS5 desaparecen («a» y «OR» son palabras vacías).
        assert_eq!(fts_query("a\" OR name:* NEAR(").unwrap(), "\"name\"* \"NEAR\"*");
        assert_eq!(fts_query("\"*-()^:"), None);
        assert_eq!(fts_query(""), None);
        assert_eq!(fts_query("ñandú").unwrap(), "\"ñandú\"*");
        // Palabras vacías fuera, salvo que no quede otra cosa.
        assert_eq!(fts_query("editor de vídeo").unwrap(), "\"editor\"* \"vídeo\"*");
        assert_eq!(fts_query("the").unwrap(), "\"the\"*");
        assert_eq!(fts_query_any("editor de vídeo").unwrap(), "\"editor\"* OR \"vídeo\"*");
        assert_eq!(fts_query_any("gimp"), None);
        assert_eq!(fts_query("Navegador").unwrap(), "(\"Navegador\"* OR \"browser\"*)");
    }

    #[test]
    fn busca_en_espanol() {
        let mut ix = Index::memory();
        ix.replace_source(
            "pacman",
            &[
                e("kdenlive", "Kdenlive", "Video editor", true),
                e("shotcut", "Shotcut", "Video editor", true),
                e("pitivi", "Pitivi", "Edit your videos", true),
                e("firefox", "Firefox", "Fast, private web browser", true),
            ],
        )
        .unwrap();
        let ids = |q: &str| ix.search(q, &[], 10).unwrap().into_iter().map(|e| e.id).collect::<Vec<_>>();
        let r = ids("editor de video");
        assert!(r.contains(&"kdenlive".to_string()) && r.contains(&"shotcut".to_string()), "{r:?}");
        // Con pocas coincidencias completas, también las que tienen alguna palabra;
        // las que tienen todas van primero.
        assert!(r.contains(&"pitivi".to_string()), "{r:?}");
        assert_ne!(r[0], "pitivi");
        assert_eq!(ids("navegador"), vec!["firefox"]);
    }

    #[test]
    fn busca_por_prefijo_y_ordena() {
        let mut ix = Index::memory();
        ix.replace_source(
            "pacman",
            &[
                e("gimp", "GIMP", "GNU Image Manipulation Program", true),
                e("gimp-help-es", "gimp-help-es", "Spanish help for GIMP", false),
                e("inkscape", "Inkscape", "Vector graphics editor", true),
            ],
        )
        .unwrap();
        let r = ix.search("gim", &[], 10).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].id, "gimp");
        let r = ix.search("vector", &[], 10).unwrap();
        assert_eq!(r[0].id, "inkscape");
        // Inyección: no rompe ni devuelve todo.
        assert!(ix.search("\" OR 1=1 --", &[], 10).unwrap().is_empty());
        // Filtro de fuente desconocida se ignora; conocida sin resultados vacía.
        assert!(ix.search("gimp", &["flatpak".into()], 10).unwrap().is_empty());
        assert_eq!(ix.search("gimp", &["'; DROP TABLE apps; --".into()], 10).unwrap().len(), 2);
        assert!(ix.search("gimp", &["-".into()], 10).unwrap().is_empty(), "todas las tiendas quitadas");
    }

    #[test]
    fn una_tarjeta_por_app() {
        let mut ix = Index::memory();
        let mut a = e("firefox", "Firefox", "web", true);
        a.appstream_id = Some("org.mozilla.firefox".into());
        let mut b = a.clone();
        b.source = "flatpak".into();
        b.id = "org.mozilla.firefox".into();
        b.popularity = 0.9;
        ix.replace_source("pacman", &[a]).unwrap();
        ix.replace_source("flatpak", &[b]).unwrap();
        ix.compute_groups();
        let r = ix.browse(None, &[], 10, 0).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].source, "pacman", "gana el repo nativo");
        assert_eq!(r[0].also, vec!["flatpak"]);
        assert!(r[0].popularity > 0.8, "con la popularidad de Flathub");
        // Sin instalar, gana el paquete mejor valorado (en Explorar y al buscar).
        ix.replace_ratings(&[("org.mozilla.Firefox".into(), [0, 0, 0, 10, 40]), ("firefox.desktop".into(), [20, 10, 0, 0, 0])]).unwrap();
        assert_eq!(ix.browse(None, &[], 10, 0).unwrap()[0].source, "flatpak");
        assert_eq!(ix.browse_sorted(None, &[], 10, 0, "rating").unwrap().len(), 1);
        assert_eq!(ix.browse_sorted(None, &[], 10, 0, "x' OR 1=1 --").unwrap().len(), 1);
        let s = ix.search("firefox", &[], 10).unwrap();
        assert_eq!((s.len(), s[0].source.as_str(), s[0].also.clone()), (1, "flatpak", vec!["pacman".to_string()]));
        // Un 5,0 con un solo voto no gana a muchos votos buenos.
        ix.replace_ratings(&[("org.mozilla.Firefox".into(), [0, 0, 0, 30, 30]), ("firefox.desktop".into(), [0, 0, 0, 0, 1])]).unwrap();
        assert_eq!(ix.browse(None, &[], 10, 0).unwrap()[0].source, "flatpak");
        // Si la de Flathub está instalada, gana esa.
        ix.replace_installed("flatpak", &[("org.mozilla.firefox".into(), "1".into())]).unwrap();
        let r = ix.browse(None, &[], 10, 0).unwrap();
        assert_eq!(r[0].source, "flatpak");
        assert!(r[0].installed);
        let s = ix.search("firefox", &[], 10).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].also.len(), 1);
    }

    #[test]
    fn valoraciones_por_paquete() {
        let mut ix = Index::memory();
        let mut d = e("discord", "Discord", "chat", true);
        d.appstream_id = Some("discord".into());
        ix.replace_source("pacman", &[d]).unwrap();
        let f = AppEntry { source: "flatpak".into(), id: "com.discordapp.Discord".into(), name: "Discord".into(), desktop: true, appstream_id: Some("com.discordapp.Discord".into()), ..Default::default() };
        ix.replace_source("flatpak", &[f]).unwrap();
        ix.replace_ratings(&[("discord.desktop".into(), [0, 0, 0, 0, 10]), ("com.discordapp.Discord".into(), [10, 0, 0, 0, 0]), ("com.discordapp.Discord.desktop".into(), [1, 0, 0, 0, 0])]).unwrap();
        let n = ix.get("pacman", "discord").unwrap();
        assert_eq!((n.rating, n.rating_n), (Some(5.0), 10));
        let f = ix.get("flatpak", "com.discordapp.Discord").unwrap();
        assert_eq!((f.rating, f.rating_n), (Some(1.0), 10), "el id con más votos gana");
        // Flatpak acepta otra variante de mayúsculas; la distro no.
        let fx = AppEntry { source: "flatpak".into(), id: "org.mozilla.firefox".into(), name: "Firefox".into(), desktop: true, ..Default::default() };
        ix.replace_source("flatpak", &[fx]).unwrap();
        let mut nf = e("firefox", "Firefox", "web", true);
        nf.appstream_id = Some("org.mozilla.firefox".into());
        ix.replace_source("pacman", &[nf]).unwrap();
        ix.replace_ratings(&[("org.mozilla.Firefox".into(), [0, 0, 0, 2, 0]), ("firefox.desktop".into(), [0, 0, 3, 0, 0])]).unwrap();
        assert_eq!(ix.get("flatpak", "org.mozilla.firefox").unwrap().rating, Some(4.0));
        assert_eq!(ix.get("pacman", "firefox").unwrap().rating, Some(3.0));
        assert_eq!(ix.package_rating("flatpak", "org.mozilla.firefox").unwrap().key, "org.mozilla.Firefox");
        assert_eq!(rating_keys("flatpak", "org.mozilla.Firefox", None, None, None), vec!["org.mozilla.Firefox", "org.mozilla.Firefox.desktop"]);
        assert_eq!(
            rating_keys("pacman", "firefox", Some("org.mozilla.firefox"), Some("firefox.desktop"), None),
            vec!["org.mozilla.firefox", "org.mozilla.firefox.desktop", "firefox.desktop"]
        );
    }

    #[test]
    fn mismo_paquete() {
        assert!(same_package("discord", "com.discordapp.discord"));
        assert!(same_package("marble-qt", "org.kde.marble"));
        assert!(same_package("f3d", "io.github.f3d_app.f3d"));
        assert!(!same_package("pantheon-music", "org.gnome.music"));
        assert!(!same_package("pantheon-photos", "org.kde.koko"));
        assert!(!same_package("org", "org.x.y"));
    }

    #[test]
    fn agrupa_por_nombre_solo_si_es_unico() {
        let mut ix = Index::memory();
        let mut d = e("discord", "Discord", "chat", true);
        d.appstream_id = Some("discord".into());
        let mut c = e("gnome-calculator", "Calculator", "calc", true);
        c.appstream_id = Some("org.gnome.Calculator".into());
        ix.replace_source("pacman", &[d, c]).unwrap();
        let fp = |id: &str, name: &str| AppEntry {
            source: "flatpak".into(),
            id: id.into(),
            name: name.into(),
            desktop: true,
            appstream_id: Some(id.into()),
            popularity: 0.7,
            ..Default::default()
        };
        ix.replace_source("flatpak", &[fp("com.discordapp.Discord", "Discord"), fp("org.x.Calculator", "Calculator"), fp("org.y.Calculator", "Calculator")]).unwrap();
        ix.compute_groups();
        let g = ix.get("pacman", "discord").unwrap();
        assert_eq!(g.grp.as_deref(), Some("com.discordapp.discord"));
        assert_eq!(ix.alternatives("com.discordapp.discord", "pacman:discord").len(), 1);
        // Nombre ambiguo en Flathub: no se agrupa.
        assert_eq!(ix.get("pacman", "gnome-calculator").unwrap().grp.as_deref(), Some("org.gnome.calculator"));
        assert_eq!(ix.browse(None, &[], 10, 0).unwrap().len(), 4);
    }

    #[test]
    fn reconoce_apps_por_su_desktop() {
        use crate::desktop::DesktopApp;
        let mut ix = Index::memory();
        let fp = |id: &str, name: &str| AppEntry {
            source: "flatpak".into(),
            id: id.into(),
            name: name.into(),
            summary: format!("{name} de Flathub"),
            icon: Some(format!("https://x/{id}.png")),
            category: Some("Network".into()),
            desktop: true,
            appstream_id: Some(id.into()),
            ..Default::default()
        };
        ix.replace_source(
            "flatpak",
            &[fp("com.brave.Browser", "Brave"), fp("sh.ppy.osu", "osu!"), fp("space.bigrat.mocktail", "Mocktail"), fp("org.gnome.Music", "Music")],
        )
        .unwrap();
        // brave-bin: repo de terceros sin AppStream, sale como paquete.
        ix.replace_source("pacman", &[e("brave-bin", "brave-bin", "binario", false), e("brave-origin-bin", "brave-origin-bin", "b", false)]).unwrap();
        let d = |id: &str, name: &str| DesktopApp { id: id.into(), name: name.into(), comment: String::new(), icon: None, exec: None };
        let fh = ix.flathub_apps();
        // Mismo id, mismo nombre y nombre que empieza igual.
        assert_eq!(Index::flathub_match(&fh, "mocktail-bin", &[d("space.bigrat.mocktail.desktop", "Mocktail")]), Some(("space.bigrat.mocktail".into(), 0)));
        assert_eq!(Index::flathub_match(&fh, "brave-bin", &[d("brave-browser.desktop", "Brave")]), Some(("com.brave.browser".into(), 1)));
        assert_eq!(Index::flathub_match(&fh, "osu-lazer-bin", &[d("osu-lazer.desktop", "osu!lazer")]), Some(("sh.ppy.osu".into(), 2)));
        // Mismo nombre pero el paquete no se parece al id: no se enlaza.
        assert_eq!(Index::flathub_match(&fh, "pantheon-music", &[d("io.elementary.music.desktop", "Music")]), None);

        let link = |id: &str, grp: Option<&str>, desk: &str, name: &str| Link {
            id: id.into(),
            grp: grp.map(String::from),
            desktop_id: desk.into(),
            name: name.into(),
            icon: Some(format!("/usr/share/icons/{id}.png")),
        };
        let mut osu = e("osu-lazer-bin", "osu!lazer", "ritmo", true);
        osu.version = "2026.1".into();
        osu.icon = Some("/usr/share/icons/osu.png".into());
        let links = [
            link("brave-bin", Some("com.brave.browser"), "brave-browser.desktop", "Brave"),
            link("brave-origin-bin", None, "brave-origin.desktop", "Brave Origin"),
            link("osu-lazer-bin", Some("sh.ppy.osu"), "osu-lazer.desktop", "osu!lazer"),
        ];
        ix.replace_links("pacman", std::slice::from_ref(&osu), &links).unwrap();
        ix.replace_installed("pacman", &[("brave-bin".into(), "1".into()), ("osu-lazer-bin".into(), "2026.1".into())]).unwrap();

        let b = ix.get("pacman", "brave-bin").unwrap();
        assert_eq!((b.name.as_str(), b.desktop, b.grp.as_deref()), ("Brave", true, Some("com.brave.browser")));
        assert_eq!(b.icon.as_deref(), Some("https://x/com.brave.Browser.png"));
        assert_eq!(b.category.as_deref(), Some("Network"));
        let o = ix.get("pacman", "brave-origin-bin").unwrap();
        assert_eq!((o.name.as_str(), o.desktop, o.grp), ("Brave Origin", true, None));
        // La del AUR: en el índice, instalada y en el grupo de Flathub.
        let a = ix.get("pacman", "osu-lazer-bin").unwrap();
        assert_eq!((a.repo.as_deref(), a.installed, a.grp.as_deref()), (Some("local"), true, Some("sh.ppy.osu")));
        assert_eq!(ix.link_desktop("pacman", "osu-lazer-bin").as_deref(), Some("osu-lazer.desktop"));
        // Una sola tarjeta por app, la instalada; y se encuentra buscando.
        let cards = ix.browse(None, &[], 20, 0).unwrap();
        let brave: Vec<_> = cards.iter().filter(|c| c.grp.as_deref() == Some("com.brave.browser")).collect();
        assert_eq!((brave.len(), brave[0].source.as_str()), (1, "pacman"));
        assert!(merge_duplicates(ix.search("osu", &[], 10).unwrap()).iter().any(|c| c.id == "osu-lazer-bin" && c.installed));
        // Recargar el catálogo nativo no pierde los enlaces.
        ix.replace_source("pacman", &[e("brave-bin", "brave-bin", "binario", false)]).unwrap();
        assert_eq!(ix.get("pacman", "brave-bin").unwrap().name, "Brave");
        // Desinstalada del AUR: desaparece.
        ix.replace_links("pacman", &[], &links[..1]).unwrap();
        assert!(ix.get("pacman", "osu-lazer-bin").is_none());
    }

    #[test]
    fn reemplazo_e_instaladas() {
        let mut ix = Index::memory();
        ix.replace_source("pacman", &[e("gimp", "GIMP", "x", true)]).unwrap();
        ix.replace_installed("pacman", &[("gimp".into(), "3.0".into())]).unwrap();
        assert!(ix.get("pacman", "gimp").unwrap().installed);
        ix.replace_source("pacman", &[e("krita", "Krita", "paint", true)]).unwrap();
        assert!(ix.get("pacman", "gimp").is_none());
        assert_eq!(ix.search("gimp", &[], 10).unwrap().len(), 0);
        assert_eq!(ix.search("krita", &[], 10).unwrap().len(), 1);
        assert_eq!(ix.browse(Some("Graphics"), &[], 10, 0).unwrap().len(), 1);
        assert_eq!(ix.count("pacman"), 1);
    }
}
