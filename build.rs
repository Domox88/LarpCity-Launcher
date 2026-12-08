fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("ProductName", "LarpCity Launcher");
        res.set("FileDescription", "Lightweight Native Rust Launcher for LarpCity");
        res.set("LegalCopyright", "LarpCity Community");
        if let Err(e) = res.compile() {
            panic!("Failed compiling Windows icon resource: {e}");
        }
    }
    println!("cargo:rerun-if-changed=assets/app.ico");
}
