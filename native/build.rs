//! Gives the program its icon and version details in Explorer.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico");
    for (key, value) in [
        ("ProductName", "DocOpen"),
        ("FileDescription", "DocOpen"), // the name in Open with and Task Manager
        ("CompanyName", "Retile"),
        ("LegalCopyright", "Copyright (c) 2026 Retile. All rights reserved."),
        ("OriginalFilename", "docopen.exe"),
    ] {
        r.set(key, value);
    }
    r.compile().expect("resources (needs the Windows SDK)");
}
