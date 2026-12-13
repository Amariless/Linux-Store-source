// Sin consola extra en Windows (no aplica en Linux, pero es lo estándar de Tauri).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Para comprobar que un binario arranca (lo usa el actualizador).
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("linux-store {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // En KDE, el selector de archivos de KDE (por el portal) en vez del de GTK.
    // Se fija al arrancar, antes de que haya otros hilos.
    #[cfg(target_os = "linux")]
    if std::env::var_os("GTK_USE_PORTAL").is_none() && std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE")) {
        std::env::set_var("GTK_USE_PORTAL", "1");
    }
    linux_store_lib::run()
}
