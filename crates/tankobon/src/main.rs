//! tankobon: the server and the command line.
//!
//!   tankobon serve [--listen ADDR] [--data DIR] [--library DIR]
//!
//! `--data` (or `TANKOBON_DATA`) holds the index (`tankobon.db`) and the decode cache; `--library` (or
//! `TANKOBON_LIBRARY`, default `<data>/library`) is the folder of series tankobon owns.
//!
//! Online sources need the extension sidecar: `--bridge` (or `TANKOBON_BRIDGE`) is the folder holding
//! `tankobon-bridge.jar` and its `lib/`, `--java` (or `TANKOBON_JAVA`, default `java`) the Java to run it with (25 for the
//! smallest and quickest sidecar; 21 works),
//! `--flaresolverr` (or `TANKOBON_FLARESOLVERR`) an optional FlareSolverr for Cloudflare-protected sites. Without a
//! bridge folder, online sources are hidden and everything else works. `TANKOBON_EXTENSION_REPOS` lists extension
//! repositories (index.pb addresses, comma-separated) to use until the owner saves a list of their own.

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: tankobon serve [--listen ADDR] [--data DIR] [--library DIR] [--bridge DIR] [--java PATH] [--flaresolverr URL]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("serve") => match serve(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("tankobon: {e}");
                ExitCode::FAILURE
            }
        },
        Some("--version" | "-V") => {
            println!("tankobon {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn serve(args: &[String]) -> Result<(), String> {
    let mut listen = "127.0.0.1:4567".to_string();
    let mut data = std::env::var_os("TANKOBON_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let mut library = std::env::var_os("TANKOBON_LIBRARY").map(PathBuf::from);
    let mut bridge = std::env::var_os("TANKOBON_BRIDGE").map(PathBuf::from);
    let mut java = std::env::var_os("TANKOBON_JAVA").map_or_else(|| PathBuf::from("java"), PathBuf::from);
    let mut flaresolverr = std::env::var("TANKOBON_FLARESOLVERR").ok().filter(|s| !s.is_empty());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| format!("{a} needs a value\n{USAGE}"));
        match a.as_str() {
            "--listen" => listen = value()?,
            "--data" => data = PathBuf::from(value()?),
            "--library" => library = Some(PathBuf::from(value()?)),
            "--bridge" => bridge = Some(PathBuf::from(value()?)),
            "--java" => java = PathBuf::from(value()?),
            "--flaresolverr" => flaresolverr = Some(value()?),
            other => return Err(format!("unknown option {other}\n{USAGE}")),
        }
    }
    std::fs::create_dir_all(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    let store = tankobon_store::Store::open(&data.join("tankobon.db")).map_err(|e| e.to_string())?;
    let library = library.unwrap_or_else(|| data.join("library"));
    std::fs::create_dir_all(&library).map_err(|e| format!("{}: {e}", library.display()))?;
    let bridge_data = data.join("bridge");
    let cfg = match bridge {
        Some(dir) if dir.join("tankobon-bridge.jar").is_file() => {
            std::fs::create_dir_all(&bridge_data).map_err(|e| format!("{}: {e}", bridge_data.display()))?;
            let mut cfg = tankobon_bridge::BridgeConfig::java(java, dir.join("tankobon-bridge.jar"), bridge_data.clone(), 192);
            if let Some(url) = flaresolverr {
                cfg.args.extend(["--flaresolverr".to_owned(), url]);
            }
            eprintln!("online sources: on (the extension sidecar starts when one is used)");
            Some(cfg)
        }
        Some(dir) => return Err(format!("{}: no tankobon-bridge.jar there", dir.display())),
        None => {
            eprintln!("online sources: off (no --bridge)");
            None
        }
    };
    // Extension repositories to offer until the owner saves a list: comma- or space-separated index.pb addresses.
    // tankobon names none itself; an installation (a container, a service file) may.
    let default_repos: Vec<String> = std::env::var("TANKOBON_EXTENSION_REPOS")
        .unwrap_or_default()
        .split([',', ' ', '\n'])
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(str::to_owned)
        .collect();
    let state = tankobon_server::AppState::new(store, library, data.join("cache").join("pages"))
        .with_bridge(cfg, bridge_data, data.join("cache").join("repos"))
        .with_default_repos(default_repos);

    let rt = tokio::runtime::Builder::new_multi_thread()
        // A few workers are plenty for one reader; each idle worker still costs a stack (docs/PERF.md).
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async move {
        match tankobon_server::scan_library(&state).await {
            Ok(r) => eprintln!("library: {} series ({} new), {} new chapters", r.series, r.new_series, r.new_chapters),
            Err(e) => eprintln!("library scan failed: {e}"),
        }
        tankobon_server::downloads::start(state.clone());
        tankobon_server::updates::start(state.clone());
        tankobon_server::cleanup::start(state.clone());
        let listener = tokio::net::TcpListener::bind(&listen).await.map_err(|e| format!("{listen}: {e}"))?;
        eprintln!("tankobon {} listening on http://{listen}", env!("CARGO_PKG_VERSION"));
        axum::serve(listener, tankobon_server::router(state))
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await
            .map_err(|e| e.to_string())
    })
}
