use std::process::Command;

fn main() {
    for source in ["../catalogue", "../taxonomy"] {
        println!("cargo:rerun-if-changed={source}");
    }
    let python = if cfg!(windows) { "python" } else { "python3" };
    let status = Command::new(python)
        .current_dir("..")
        .args(["-B", "-m", "taxonomy.public"])
        .status()
        .expect("Python is needed to build the public AviList catalogue");
    assert!(status.success(), "Public AviList catalogue build failed");
    tauri_build::build()
}
