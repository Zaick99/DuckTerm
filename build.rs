fn main() {
    println!("cargo:rerun-if-changed=assets/duck.ico");
    // Le librerie di Windows solo da System32, mai dalla cartella dell'eseguibile.
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/duck.ico");
        r.set("ProductName", "DuckTerm");
        r.set("FileDescription", "DuckTerm");
        r.compile().expect("icona dell'eseguibile");
    }
}
