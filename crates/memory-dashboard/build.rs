//! The dashboard embeds `frontend/dist` via rust-embed. A fresh
//! checkout has no frontend build yet, so guarantee the folder and a
//! placeholder index exist — `cargo build` must never depend on npm
//! having run first. `npm run build` in frontend/ replaces it.
use std::path::Path;

fn main() {
    let dist = Path::new("../../frontend/dist");
    let index = dist.join("index.html");
    if !index.exists() {
        let _ = std::fs::create_dir_all(dist);
        let _ = std::fs::write(
            &index,
            "<!doctype html><title>hermes-memory</title>\
             <p>Frontend dashboard belum dibangun. \
             Jalankan <code>npm run build</code> di folder frontend/.</p>",
        );
    }
    println!("cargo:rerun-if-changed=../../frontend/dist");
}
