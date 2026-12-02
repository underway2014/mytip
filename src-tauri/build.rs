fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/macos_appearance.m");
        cc::Build::new()
            .file("src/macos_appearance.m")
            .flag("-fobjc-arc")
            .compile("mytip_appearance");
        println!("cargo:rustc-link-lib=framework=Cocoa");
        println!("cargo:rustc-link-lib=framework=WebKit");
    }
    tauri_build::build()
}
