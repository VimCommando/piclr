use std::env;
use std::fs;
use std::io::Read;
use std::path::PathBuf;

const DATASTAR_ASSET: &str = "assets/vendor/datastar/datastar-rocket.js";
const DATASTAR_URL: &str =
    "https://cdn.jsdelivr.net/gh/starfederation/datastar@1.0.5/bundles/datastar-rocket.js";

fn main() {
    println!("cargo:rerun-if-env-changed=PICLR_NO_FETCH");
    println!("cargo:rerun-if-changed={DATASTAR_ASSET}");

    ensure_datastar();

    #[cfg(feature = "tauri")]
    tauri_build::build();
}

fn ensure_datastar() {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
    let path = PathBuf::from(manifest_dir).join(DATASTAR_ASSET);

    if path.exists() {
        return;
    }

    if env::var("PICLR_NO_FETCH").is_ok() {
        panic!("{DATASTAR_ASSET} is missing and PICLR_NO_FETCH is set");
    }

    if let Some(parent) = path.parent() {
        if let Err(err) = fs::create_dir_all(parent) {
            panic!("Failed to create assets directory: {err}");
        }
    }

    let response = ureq::get(DATASTAR_URL).call();
    if let Err(err) = response {
        panic!("Failed to fetch {DATASTAR_ASSET}: {err}");
    }
    let response = response.unwrap();
    let mut reader = response.into_reader();
    let mut body = Vec::new();
    reader
        .read_to_end(&mut body)
        .unwrap_or_else(|err| panic!("Failed to read {DATASTAR_ASSET}: {err}"));
    fs::write(&path, body).unwrap_or_else(|err| panic!("Failed to write {DATASTAR_ASSET}: {err}"));
}
