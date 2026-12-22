//! Bakes every light driver in drivers/*.json into the binary, so adding
//! support for a new light is just adding a file there.

use std::fmt::Write;

fn main() {
    println!("cargo:rerun-if-changed=drivers");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("drivers");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("drivers/ exists")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let mut code = String::from("pub const BUILTIN_DRIVERS: &[(&str, &str)] = &[\n");
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        writeln!(
            code,
            "    ({name:?}, include_str!({:?})),",
            f.display().to_string()
        )
        .unwrap();
    }
    code.push_str("];\n");
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("drivers.rs");
    std::fs::write(out, code).unwrap();
}
