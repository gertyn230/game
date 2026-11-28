#[cfg(windows)]
fn main() {
    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.set("FileDescription", "Pixel Village");
    res.set("ProductName", "Pixel Village");
    res.set("CompanyName", "gertyn230");
    res.set("LegalCopyright", "Copyright (c) 2026 gertyn230. All rights reserved.");
    res.set("OriginalFilename", "client.exe");
    if let Err(e) = res.compile() {
        eprintln!("Warning: Failed to compile windows resource: {}", e);
    }
}

#[cfg(not(windows))]
fn main() {}
