use std::{env, fs, path::Path};

/// Idiomas: los que haya en src/locales, sin apuntarlos en ningún otro sitio.
fn locales() {
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../src/locales");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    let items: String = files
        .iter()
        .map(|p| format!("({:?}, include_str!({:?})),", p.file_stem().unwrap().to_str().unwrap(), p.to_str().unwrap()))
        .collect();
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("locales.rs"), format!("&[{items}]")).unwrap();
}

fn main() {
    locales();
    tauri_build::build()
}
