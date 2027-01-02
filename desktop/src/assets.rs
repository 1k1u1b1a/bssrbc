pub fn open_web(path: &str) -> Option<(Vec<u8>, &'static str)> {
    let relative = match path.trim_start_matches('/') {
        "" => "index.html",
        name => name,
    };
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/target/web/assets.rs"))
}

#[test]
fn packaged_ui() {
    let (page, mime) = open_web("/").unwrap();
    assert!(mime.starts_with("text/html"));
    assert!(std::str::from_utf8(&page).unwrap().contains("RBC"));
    assert!(open_web("/../index.html").is_none());
}
