fn main() {
    println!("cargo:rerun-if-changed=assets/duck.ico");
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/duck.ico");
        r.set("ProductName", "DuckTerm");
        r.set("FileDescription", "DuckTerm");
        r.compile().expect("icona dell'eseguibile");
    }
}
