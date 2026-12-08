fn main() {
    // The icons are compiled into the program: rebuild when they or the window/bundle settings change, so an old icon
    // can never stay in a new build.
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-changed=nsis");
    println!("cargo:rerun-if-changed=tauri.conf.json");
    tauri_build::build()
}
