/// Il distintivo della versione è un'immagine nel repository: va aggiornato a ogni versione.
#[test]
fn the_badge_tells_this_version() {
    let read = |f: &str| std::fs::read_to_string(format!("{}/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let v = env!("CARGO_PKG_VERSION");
    assert!(read("assets/readme/badge-release.svg").contains(&format!(">{v}<")), "badge-release.svg");
    assert!(read("README.md").contains(&format!("alt=\"Release {v}\"")), "README.md");
}
