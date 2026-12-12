#[cfg(windows)]
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.set("FileDescription", "Pixel Village");
    res.set("ProductName", "Pixel Village");
    res.set("CompanyName", "gertyn230");
    res.set("LegalCopyright", "Copyright (c) 2026 gertyn230. All rights reserved.");
    res.set("OriginalFilename", "PixelVillage.exe");
    match res.compile() {
        Ok(()) => {
            if let Ok(out_dir) = std::env::var("OUT_DIR") {
                for name in ["resource.lib", "libresource.a"] {
                    let path = std::path::Path::new(&out_dir).join(name);
                    if path.exists() {
                        println!("cargo:rustc-link-arg-bins={}", path.display());
                        break;
                    }
                }
            }
        }
        Err(e) => {
            println!("cargo:warning=Failed to compile windows resource: {}", e);
        }
    }
}

#[cfg(not(windows))]
fn main() {}
