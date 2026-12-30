fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=memclean.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("memclean.ico");
        res.set_manifest_file("app.manifest");
        res.set("FileDescription", "MemClean - High-Performance Windows Memory & Latency Optimizer");
        res.set("ProductName", "MemClean");
        res.set("OriginalFilename", "memclean.exe");
        res.set("LegalCopyright", "Copyright (C) 2026 Xenonesis. All rights reserved.");
        res.set("CompanyName", "MemClean Open Source Project");
        let version = env!("CARGO_PKG_VERSION");
        res.set("ProductVersion", version);
        res.set("FileVersion", &format!("{}.0", version));
        let _ = res.compile();
    }
}
