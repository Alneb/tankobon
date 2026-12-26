//! Against the real sidecar and a real extension, over the network. Skipped unless both are given:
//! `TANKOBON_BRIDGE_JAR=$PWD/bridge/build/bridge/tankobon-bridge.jar TANKOBON_TEST_EXTENSION=/abs/mangadex.jar cargo test -p tankobon-bridge --test real_sidecar`

use serde_json::json;
use std::path::PathBuf;
use std::time::Duration;
use tankobon_bridge::{Bridge, BridgeConfig, ExtRef, ExtensionInfo, MangaPage, RemotePage, SeriesUpdate};

#[tokio::test]
async fn mangadex_end_to_end() {
    let (Some(jar), Some(ext)) = (std::env::var_os("TANKOBON_BRIDGE_JAR"), std::env::var_os("TANKOBON_TEST_EXTENSION")) else {
        return;
    };
    let java = std::env::var_os("JAVA").map_or_else(|| PathBuf::from("java"), PathBuf::from);
    let data = tempfile::tempdir().expect("tmp");
    let mut cfg = BridgeConfig::java(java, PathBuf::from(jar), data.path().to_path_buf(), 192);
    cfg.call_timeout = Duration::from_secs(120);
    let b = Bridge::new(Some(cfg));
    let info: ExtensionInfo = b.call("install", json!({ "file": ext.to_string_lossy() })).await.expect("install");
    assert!(!info.sources.is_empty());
    let src = info.sources.iter().find(|s| s.lang == "en").unwrap_or(&info.sources[0]).clone();
    let r = ExtRef { jar: info.jar.clone(), class: info.class.clone() };
    let pop: MangaPage = b.call("popular", json!({ "ext": r, "source": src.id, "page": 1 })).await.expect("popular");
    assert!(!pop.mangas.is_empty());
    let mut found = None;
    for m in &pop.mangas {
        let up: SeriesUpdate = b.call("update", json!({ "ext": r, "source": src.id, "manga": m })).await.expect("update");
        if let Some(c) = up.chapters.last() {
            found = Some(c.clone());
            break;
        }
    }
    let ch = found.expect("a popular series with chapters");
    let pages: Vec<RemotePage> = b.call("pages", json!({ "ext": r, "source": src.id, "chapter": ch })).await.expect("pages");
    assert!(!pages.is_empty());
    let img: tankobon_bridge::FetchedImage = b.call("image", json!({ "ext": r, "source": src.id, "page": pages[0] })).await.expect("image");
    assert!(img.size > 1000);
    if let Some(cover) = pop.mangas[0].thumbnail_url.clone() {
        let t: tankobon_bridge::FetchedImage =
            b.call("thumbnail", json!({ "ext": r, "source": src.id, "url": cover })).await.expect("thumbnail");
        assert!(t.size > 1000);
        let _ = std::fs::remove_file(&t.path);
    }
    let _ = std::fs::remove_file(&img.path);

    // QuickJs in the JVM runs its scripts in QuickJS here, and hands back what Android's would.
    let js = |script: &'static str| b.call_value("js", json!({ "script": script }));
    assert_eq!(js("6 * 7").await.expect("int"), json!({ "class": "Integer", "value": "42" }));
    assert_eq!(js("[1, 2, 3]").await.expect("ints"), json!({ "class": "int[]", "value": "[1, 2, 3]" }));
    assert_eq!(js("['a', 'b']").await.expect("strings"), json!({ "class": "String[]", "value": "[a, b]" }));
    assert_eq!(js("2.5").await.expect("double"), json!({ "class": "Double", "value": "2.5" }));
    assert_eq!(js("({})").await.expect("object"), json!({ "class": null, "value": null }));
    let e = js("throw new Error('nope')").await.expect_err("throws");
    assert!(e.to_string().contains("nope"), "{e}");

    // The first start records an AOT cache as it exits; the next start uses it.
    let pid = b.pid().await.expect("running");
    b.stop().await;
    let aot = data.path().join("aot");
    let deadline = std::time::Instant::now() + Duration::from_secs(150);
    while std::path::Path::new(&format!("/proc/{pid}")).exists() && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let cached = std::fs::read_dir(&aot).expect("aot dir").flatten().any(|e| e.file_name().to_string_lossy().ends_with(".aot"));
    assert!(cached, "no AOT cache in {}", aot.display());
    let t = std::time::Instant::now();
    let hello = b.call_value("hello", json!({})).await.expect("hello after restart");
    eprintln!("second start with the AOT cache: {:?}", t.elapsed());
    assert_eq!(hello["protocol"], json!(1));
    assert_eq!(b.starts(), 2);
    b.stop().await;
}
