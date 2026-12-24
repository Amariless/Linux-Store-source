//! Qué ha fallado, para poder decir algo útil en la pestaña: no es lo mismo no
//! tener internet que itch.io haya cambiado y haga falta actualizar la app.

use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Sin conexión, o no contesta.
    Net,
    /// itch.io contesta con un error suyo: suele pasarse solo.
    Server,
    /// Contesta, pero no como se esperaba: ha cambiado algo.
    Format,
    /// butler no arranca o no entiende lo que se le pide.
    Butler,
    /// Hay que entrar, o la sesión ya no vale.
    Login,
    /// El juego no está, no es tuyo o no tiene nada para Linux.
    Game,
    Cancelled,
    Other,
}

#[derive(Serialize, Clone, Debug)]
pub struct Problem {
    pub kind: Kind,
    pub text: String,
    /// Lo que dijo el programa o el servidor, tal cual.
    pub detail: Option<String>,
}

impl Problem {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Problem { kind, text: text.into(), detail: None }
    }
    pub fn with(mut self, d: impl std::fmt::Display) -> Self {
        self.detail = Some(d.to_string().chars().take(600).collect());
        self
    }
    pub fn net(e: impl std::fmt::Display) -> Self {
        Problem::new(Kind::Net, tr!("No se ha podido hablar con itch.io. Comprueba tu conexión.")).with(e)
    }
    pub fn server(code: u16) -> Self {
        Problem::new(Kind::Server, tr!("itch.io está fallando ahora mismo. Suele arreglarse solo: prueba dentro de un rato.")).with(format!("HTTP {code}"))
    }
    pub fn format(what: impl std::fmt::Display) -> Self {
        Problem::new(Kind::Format, tr!("itch.io ha cambiado algo que esta versión de Linux Store no entiende. Mira si hay una versión nueva de Linux Store.")).with(what)
    }
    pub fn butler(what: impl std::fmt::Display) -> Self {
        Problem::new(Kind::Butler, tr!("butler, el instalador de itch.io, no responde como se esperaba.")).with(what)
    }
    pub fn login() -> Self {
        Problem::new(Kind::Login, tr!("Entra en tu cuenta de itch.io para seguir."))
    }

    /// Un error de butler. Los códigos son los de butlerd/codes.go.
    pub fn from_rpc(e: &Value) -> Self {
        let msg = e["message"].as_str().unwrap_or("?");
        let status = e["data"]["apiError"]["statusCode"].as_u64().unwrap_or(0);
        let game = |t: String| Problem::new(Kind::Game, t).with(msg);
        match e["code"].as_i64().unwrap_or(0) {
            499 | 410 => Problem::new(Kind::Cancelled, tr!("Cancelado.")),
            9000 => Problem::net(msg),
            12000 => match status {
                401 | 403 if msg.contains("/profile") || msg.contains("key") => Problem::new(Kind::Login, tr!("itch.io no acepta esa clave o la sesión ha caducado. Vuelve a entrar.")).with(msg),
                401 | 403 => game(tr!("Tu cuenta no tiene acceso a este juego.")),
                404 => game(tr!("Este juego ya no está en itch.io.")),
                429 => Problem::new(Kind::Server, tr!("itch.io pide ir más despacio. Espera un momento y vuelve a probar.")).with(msg),
                500..=599 => Problem::server(status as u16).with(msg),
                _ => Problem::format(msg),
            },
            20000 => Problem::login(),
            2001 => game(tr!("Este juego no tiene ningún archivo que se pueda instalar en este equipo.")),
            3001 => game(tr!("Su autor lo tiene en otra página web, no en itch.io: hay que descargarlo desde allí.")),
            3002 => game(tr!("El archivo del juego está dañado o en un formato que no se puede abrir.")),
            3003 => Problem::new(Kind::Other, tr!("No hay espacio suficiente en el disco.")).with(msg),
            3006 => game(tr!("El autor ha cambiado o quitado ese archivo. Vuelve a abrir la ficha.")),
            // Método o parámetros que ya no existen.
            -32601 | -32602 => Problem::butler(msg),
            _ if msg.contains("No profiles found") => Problem::login(),
            _ if msg.contains("No manager for installer") => game(tr!("El archivo del juego está dañado o en un formato que no se puede abrir.")),
            _ => Problem::new(Kind::Other, tr!("butler no ha podido terminar.")).with(msg),
        }
    }
}

/// Errores del disco y de la propia app, que ya vienen explicados.
impl From<String> for Problem {
    fn from(s: String) -> Self {
        Problem::new(Kind::Other, s)
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.text)?;
        self.detail.as_ref().map_or(Ok(()), |d| write!(f, " ({d})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn errores_de_butler() {
        let kind = |v: Value| Problem::from_rpc(&v).kind;
        assert_eq!(kind(json!({"code": -32603, "message": "No profiles found"})), Kind::Login);
        assert_eq!(kind(json!({"code": 12000, "message": "itch.io API error (403): /profile: invalid key", "data": {"apiError": {"statusCode": 403}}})), Kind::Login);
        assert_eq!(kind(json!({"code": 12000, "message": "x", "data": {"apiError": {"statusCode": 503}}})), Kind::Server);
        assert_eq!(kind(json!({"code": 12000, "message": "x", "data": {"apiError": {"statusCode": 404}}})), Kind::Game);
        assert_eq!(kind(json!({"code": -32601, "message": "Method 'X' not found"})), Kind::Butler);
        assert_eq!(kind(json!({"code": 499})), Kind::Cancelled);
        assert_eq!(kind(json!({})), Kind::Other);
    }
}
