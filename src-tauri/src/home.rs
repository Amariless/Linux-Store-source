//! Listas de la portada que publica Flathub: app del día, selección de la
//! semana, en tendencia y novedades. Se guardan (solo los ids) para que la
//! portada salga al instante y sin red.

use crate::http;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const API: &str = "https://flathub.org/api/v2";
const PER_LIST: usize = 30;

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Lists {
    pub day: Vec<String>,
    pub week: Vec<String>,
    pub trending: Vec<String>,
    pub fresh: Vec<String>,
}

/// Solo ids con forma de app-id: lo demás se descarta.
fn ids(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|h| h.get("app_id")?.as_str())
        .filter(|i| i.len() < 256 && i.contains('.') && i.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)))
        .map(String::from)
        .collect()
}

/// Fecha UTC «AAAA-MM-DD» de unos segundos Unix.
pub fn date(secs: u64) -> String {
    // Algoritmo «civil_from_days» de Howard Hinnant.
    let z = (secs / 86400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn fetch(today: &str) -> Result<Lists, String> {
    let list = |name: &str| http::get_json(&format!("{API}/collection/{name}?page=1&per_page={PER_LIST}")).map(|v| ids(&v, "hits"));
    let pick = |name: &str| http::get_json(&format!("{API}/app-picks/{name}/{today}")).unwrap_or(Value::Null);
    let day = pick("app-of-the-day");
    Ok(Lists {
        day: ids(&serde_json::json!({ "d": [day] }), "d"),
        week: ids(&pick("apps-of-the-week"), "apps"),
        trending: list("trending")?,
        fresh: list("recently-added")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fechas() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(951_782_400), "2000-02-29");
        assert_eq!(date(1_796_256_000), "2026-12-03");
    }

    #[test]
    fn descarta_ids_raros() {
        let v = serde_json::json!({"hits":[{"app_id":"org.a.B"},{"app_id":"../x"},{"app_id":"a b.c"},{"name":"x"}]});
        assert_eq!(ids(&v, "hits"), vec!["org.a.B".to_string()]);
    }
}
