//! Lo que no se puede perder aunque algo vaya mal: las listas de lo instalado y
//! los cerrojos de la app.

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Coge el cerrojo aunque otro hilo haya fallado con él en la mano: un fallo al
/// leer la respuesta de una tienda no puede dejar inútil el resto de la app.
pub trait Hold<T> {
    fn hold(&self) -> MutexGuard<'_, T>;
}

impl<T> Hold<T> for Mutex<T> {
    fn hold(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn beside(p: &Path, what: &str) -> PathBuf {
    p.with_extension(format!("{what}.json"))
}

fn raw(p: &Path) -> Option<Vec<Value>> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

/// Una lista guardada. Lo que no se entienda se salta sin perder lo demás, y si
/// el archivo está roto vale la copia de la vez anterior.
pub fn load_list<T: DeserializeOwned>(p: &Path) -> Vec<T> {
    let v = raw(p).or_else(|| raw(&beside(p, "anterior"))).unwrap_or_default();
    v.into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect()
}

/// La guarda. Lo que no se entendía al leerla (de otra versión, por ejemplo) se
/// queda dentro, y un archivo roto se aparta en vez de pisarlo.
pub fn save_list<T: Serialize + DeserializeOwned>(p: &Path, list: &[T]) -> Result<(), String> {
    let old = std::fs::read(p).ok();
    let had: Option<Vec<Value>> = old.as_deref().and_then(|b| serde_json::from_slice(b).ok());
    match (&old, &had) {
        (Some(b), Some(_)) => crate::appimage::write_atomic(&beside(p, "anterior"), b, 0o600)?,
        (Some(b), None) => crate::appimage::write_atomic(&beside(p, "roto"), b, 0o600)?,
        _ => {}
    }
    let had = had.or_else(|| raw(&beside(p, "anterior"))).unwrap_or_default();
    let mut v: Vec<Value> = list.iter().map(serde_json::to_value).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    v.extend(had.into_iter().filter(|x| serde_json::from_value::<T>(x.clone()).is_err()));
    let t = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    crate::appimage::write_atomic(p, t.as_bytes(), 0o600)
}

/// Respuestas estropeadas a partir de una buena, para probar que ningún lector
/// se cae con ellas: vacía, cortada por cualquier sitio, de otra clase, con los
/// valores cambiados de tipo o con anidamiento sin fin.
#[cfg(test)]
pub fn broken(good: &str) -> Vec<String> {
    let mut v: Vec<String> = ["", " ", "null", "[]", "{}", "0", "\"\"", "[null]", "[[]]", "{\"data\":null}", "{\"data\":{}}", "{\"data\":[null,1,\"a\",[]]}", "<html><body>502 Bad Gateway</body></html>", "\u{0}\u{0}\u{fffd}", "<", "</", "<!--", "&", "&#", "&#x110000;"].map(String::from).to_vec();
    v.extend(["[", "{\"a\":", "<div>", "<ul><li>", "&amp;"].map(|s| s.repeat(20_000)));
    let cuts = good.char_indices().map(|(i, _)| i).collect::<Vec<_>>();
    v.extend(cuts.iter().step_by((cuts.len() / 300).max(1)).map(|i| good[..*i].to_string()));
    // Y sin el principio.
    v.extend(cuts.iter().step_by((cuts.len() / 100).max(1)).map(|i| good[*i..].to_string()));
    if let Ok(j) = serde_json::from_str::<Value>(good) {
        for bad in [Value::Null, Value::from(-1), Value::from(u64::MAX), Value::from(1e300), Value::from("\u{202e}ñ\n\u{0}"), Value::from(""), Value::from(vec![Value::Null]), serde_json::json!({"x": 1})] {
            for n in 0..count(&j) {
                let mut c = j.clone();
                swap(&mut c, &mut { n }, &bad);
                v.push(c.to_string());
            }
        }
    }
    v
}

#[cfg(test)]
fn count(v: &Value) -> usize {
    1 + match v {
        Value::Array(a) => a.iter().map(count).sum(),
        Value::Object(o) => o.values().map(count).sum(),
        _ => 0,
    }
}

/// Cambia el valor número `n` (en profundidad) por otro.
#[cfg(test)]
fn swap(v: &mut Value, n: &mut usize, by: &Value) -> bool {
    if *n == 0 {
        *v = by.clone();
        return true;
    }
    *n -= 1;
    match v {
        Value::Array(a) => a.iter_mut().any(|x| swap(x, n, by)),
        Value::Object(o) => o.values_mut().any(|x| swap(x, n, by)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    struct T {
        id: u32,
    }

    #[test]
    fn la_lista_no_se_pierde() {
        let d = std::env::temp_dir().join(format!("ls-keep-{}", std::process::id()));
        let p = d.join("lista.json");
        assert!(load_list::<T>(&p).is_empty());
        save_list(&p, &[T { id: 1 }]).unwrap();
        save_list(&p, &[T { id: 1 }, T { id: 2 }]).unwrap();
        // Una entrada que no se entiende no se lleva a las demás, y se conserva.
        std::fs::write(&p, r#"[{"id":1},{"id":"raro"},{"id":2}]"#).unwrap();
        assert_eq!(load_list::<T>(&p).len(), 2);
        save_list(&p, &[T { id: 3 }]).unwrap();
        assert!(std::fs::read_to_string(&p).unwrap().contains("raro"));
        assert_eq!(load_list::<T>(&p), [T { id: 3 }]);
        // Cortado a medias: vale lo anterior, y guardar no lo pisa.
        for bad in ["", "[{\"id\":3", "{}", "\u{0}\u{0}"] {
            std::fs::write(&p, bad).unwrap();
            let v = load_list::<T>(&p);
            assert_eq!(v.len(), 2, "{bad:?}");
            save_list(&p, &v).unwrap();
            assert_eq!(load_list::<T>(&p).len(), 2);
            assert_eq!(std::fs::read_to_string(beside(&p, "roto")).unwrap(), bad);
            save_list(&p, &v).unwrap();
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn un_cerrojo_de_un_hilo_caido_se_puede_usar() {
        let m = std::sync::Arc::new(Mutex::new(1));
        let m2 = m.clone();
        let _ = std::thread::spawn(move || {
            let _g = m2.lock();
            panic!("a propósito");
        })
        .join();
        assert_eq!(*m.hold(), 1);
    }
}
