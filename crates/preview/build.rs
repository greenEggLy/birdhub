use std::{fs, path::Path};

fn main() {
    let revision = "b2065d21f2fa40c732d7b2eccb04ddf097366659";
    let source = Path::new("../../.cache").join(format!("LibRaw-{revision}"));
    let makefile = fs::read_to_string(source.join("Makefile.am"))
        .expect("Run python3 tools/fetch_libraw.py before building birdhub-preview");
    let mut lib = cc::Build::new();
    lib.cpp(true)
        .std("c++17")
        .include(&source)
        .define("LIBRAW_NODLL", None)
        .warnings(false)
        .flag_if_supported("-Wno-deprecated-declarations")
        .flag_if_supported("/EHsc");
    // Compile precisely the sources in the pinned release's thread-safe target.
    let list = makefile.split_once("lib_libraw_a_SOURCES =").unwrap().1;
    let files = list.split("\n\n").next().unwrap().replace("\\\n", " ");
    for file in files.split_whitespace().filter(|p| p.ends_with(".cpp")) {
        lib.file(source.join(file));
    }
    lib.file("native/bridge.cpp").compile("birdhub_libraw");
    println!("cargo:rerun-if-changed={}", source.display());
    println!("cargo:rerun-if-changed=native/bridge.cpp");
    println!("cargo:rustc-env=LIBRAW_REV={revision}");
}
