//! Build helpers for AnyVector, run from the repository root:
//!
//! ```text
//! cargo run -p xtask -- brand      # app icon, logo and installer pictures from the brand SVGs
//! cargo run -p xtask -- licenses   # the Legal Notices text (open-source components and licenses)
//! cargo run -p xtask -- versions   # the README's list of the latest versions, and the texts of the releases
//! ```

mod brand;
mod licenses;
mod versions;

use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The repository root (the parent of this crate).
pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask lives in the repository").to_path_buf()
}

fn main() {
    let cmd = std::env::args().nth(1).unwrap_or_default();
    let result = match cmd.as_str() {
        "brand" => brand::run(),
        "licenses" => licenses::run(),
        "versions" => versions::run(),
        _ => {
            eprintln!("usage: cargo run -p xtask -- <brand|licenses|versions>");
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
