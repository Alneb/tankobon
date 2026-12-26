//! tankobon: the server and the command line.
//!
//!   tankobon serve [--listen ADDR] [--data DIR] [--library DIR] [--raw DIR]
//!   tankobon import FILE.tachibk [--data DIR] [--dry-run]
//!   tankobon health [ADDR]
//!
//! `--data` (or `TANKOBON_DATA`) holds the index (`tankobon.db`) and the decode cache; `--library` (or
//! `TANKOBON_LIBRARY`, default `<data>/library`) is the folder of series tankobon owns.
//! `--raw` (or `TANKOBON_RAW`) is a folder of volumes as they were obtained, for Prepare (docs/PREPARE.md); it is only
//! read.
//!
//! Online sources need the extension sidecar: `--bridge` (or `TANKOBON_BRIDGE`) is the folder holding
//! `tankobon-bridge.jar` and its `lib/`, `--java` (or `TANKOBON_JAVA`, default `java`) the Java to run it with (25 for the
//! smallest and quickest sidecar; 21 works),
//! `--flaresolverr` (or `TANKOBON_FLARESOLVERR`) an optional FlareSolverr for Cloudflare-protected sites. Without a
//! bridge folder, online sources are hidden and everything else works. `TANKOBON_EXTENSION_REPOS` lists extension
//! repositories (index.pb addresses, comma-separated) to use until the owner saves a list of their own.
//!
//! `TANKOBON_IGNORE` names folders in the library that are not series (comma-separated). `TANKOBON_IMPORT_FROM` is a
//! folder of Suwayomi's or Mihon's backups: the newest is imported at the first start (docs/IMPORT.md).
//!
//! Who may do what: `--auth none` (the default: whoever reaches the address) or `--auth proxy`, where a reverse proxy at
//! `--trusted-proxy` signs people in and `--full-group` and `--read-group` say what its groups may do (docs/AUTH.md).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tankobon_server::auth::{Auth, Cidr, Proxy};

const USAGE: &str = "usage: tankobon serve [--listen ADDR] [--data DIR] [--library DIR] [--raw DIR]\n                      [--bridge DIR] [--java PATH] [--flaresolverr URL]\n                      [--auth none|proxy] [--trusted-proxy CIDR]... [--full-group NAME]... [--read-group NAME]...\n       tankobon import FILE.tachibk [--data DIR] [--dry-run]\n       tankobon health [ADDR]";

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
        Some("import") => match import(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("tankobon: {e}");
                ExitCode::FAILURE
            }
        },
        Some("health") => match health(args.get(1).map_or("127.0.0.1:4567", String::as_str)) {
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

/// `tankobon import FILE.tachibk`: a Suwayomi or Mihon backup's series, categories and where you were (docs/IMPORT.md).
fn import(args: &[String]) -> Result<(), String> {
    let mut data = std::env::var_os("TANKOBON_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let (mut file, mut dry_run) = (None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--data" => data = PathBuf::from(it.next().ok_or_else(|| format!("--data needs a value\n{USAGE}"))?),
            "--dry-run" => dry_run = true,
            other if other.starts_with('-') => return Err(format!("unknown option {other}\n{USAGE}")),
            path if file.is_none() => file = Some(PathBuf::from(path)),
            other => return Err(format!("one backup at a time, not also {other}")),
        }
    }
    let file = file.ok_or_else(|| format!("which backup?\n{USAGE}"))?;
    let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let backup = tankobon_import::read(&bytes).map_err(|e| format!("{}: {e}", file.display()))?;
    std::fs::create_dir_all(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    let mut store = tankobon_store::Store::open(&data.join("tankobon.db")).map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let r = store.import(&backup.categories, &backup.series, now, dry_run).map_err(|e| e.to_string())?;
    println!("{}", if dry_run { "dry run: nothing was changed. It would import" } else { "imported" });
    println!("  {} series ({} new), {} categories ({} new)", r.series, r.new_series, backup.categories.len(), r.new_categories);
    println!("  {} chapters ({} new), {} newly read, {} newly bookmarked", r.chapters, r.new_chapters, r.newly_read, r.newly_bookmarked);
    let local = backup.series.iter().filter(|s| s.source == tankobon_store::LOCAL).count();
    if local > 0 {
        println!("  {local} series are folders: each shows once its folder is in the library folder, under the same name");
    }
    let mut missing: std::collections::BTreeMap<i64, usize> = std::collections::BTreeMap::new();
    for s in backup.series.iter().filter(|s| s.source != tankobon_store::LOCAL) {
        if store.source(s.source).map_err(|e| e.to_string())?.is_none() {
            *missing.entry(s.source).or_default() += 1;
        }
    }
    for (id, n) in missing {
        let name = backup.sources.get(&id).filter(|n| !n.is_empty()).map_or("a source the backup does not name", String::as_str);
        println!("  {n} series need an extension that is not installed yet: {name} ({id})");
    }
    Ok(())
}

/// The newest backup in `folder`, by the date in its name (Suwayomi's end in it) and then by its time.
fn newest_backup(folder: &Path) -> std::io::Result<Option<PathBuf>> {
    let mut all: Vec<_> = std::fs::read_dir(folder)?
        .filter_map(|e| {
            let e = e.ok()?;
            let p = e.path();
            (p.extension()? == "tachibk").then(|| (e.metadata().and_then(|m| m.modified()).ok(), p))
        })
        .collect();
    all.sort();
    Ok(all.pop().map(|(_, p)| p))
}

/// Imports the newest backup in `folder`, once: a mark in `data` keeps later starts from doing it again. A failure
/// is told and tried again at the next start; the server runs without it.
fn import_once(folder: &Path, data: &Path) {
    let mark = data.join("imported-from");
    if mark.exists() {
        return;
    }
    let done = newest_backup(folder).map_err(|e| e.to_string()).and_then(|f| {
        let f = f.ok_or("no .tachibk file there")?;
        eprintln!("first start: importing {}", f.display());
        import(&[f.to_string_lossy().into_owned(), "--data".into(), data.to_string_lossy().into_owned()])?;
        std::fs::write(&mark, format!("{}\n", f.display())).map_err(|e| e.to_string())
    });
    if let Err(e) = done {
        eprintln!("importing from {}: {e}", folder.display());
    }
}

/// Whether a server answers at `addr`: for a container's health check, which has no curl.
fn health(addr: &str) -> Result<(), String> {
    use std::io::{Read, Write};
    let wait = Some(std::time::Duration::from_secs(4));
    let ask = || -> std::io::Result<String> {
        let mut s = std::net::TcpStream::connect(addr)?;
        s.set_read_timeout(wait)?;
        s.set_write_timeout(wait)?;
        s.write_all(b"GET /health HTTP/1.0\r\n\r\n")?;
        let mut got = String::new();
        s.take(4096).read_to_string(&mut got)?;
        Ok(got)
    };
    let got = ask().map_err(|e| format!("{addr}: {e}"))?;
    if got.split(' ').nth(1) == Some("200") { Ok(()) } else { Err(format!("{addr} answered: {}", got.lines().next().unwrap_or(""))) }
}

/// Waits for Ctrl-C or, from a service manager or a container, SIGTERM.
async fn told_to_stop() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut term) => {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
        }
        Err(_) => {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
}

/// The sign-in settings, refused when they cannot mean what was typed.
fn sign_in(proxied: bool, trusted: Vec<Cidr>, full: Vec<String>, read: Vec<String>) -> Result<Auth, String> {
    if !proxied {
        if trusted.is_empty() && full.is_empty() && read.is_empty() {
            return Ok(Auth::Open);
        }
        return Err("--trusted-proxy, --full-group and --read-group belong to --auth proxy".into());
    }
    if trusted.is_empty() {
        return Err("--auth proxy needs --trusted-proxy: the address the proxy connects from (anyone else could claim to be you)".into());
    }
    let or = |given: Vec<String>, name: &str| if given.is_empty() { vec![name.to_owned()] } else { given };
    Ok(Auth::Proxy(Proxy { trusted, full: or(full, "tankobon"), read: or(read, "tankobon-guest") }))
}

fn serve(args: &[String]) -> Result<(), String> {
    let mut listen = "127.0.0.1:4567".to_string();
    let mut data = std::env::var_os("TANKOBON_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let mut library = std::env::var_os("TANKOBON_LIBRARY").map(PathBuf::from);
    let mut raw = std::env::var_os("TANKOBON_RAW").filter(|v| !v.is_empty()).map(PathBuf::from);
    let mut bridge = std::env::var_os("TANKOBON_BRIDGE").map(PathBuf::from);
    let mut java = std::env::var_os("TANKOBON_JAVA").map_or_else(|| PathBuf::from("java"), PathBuf::from);
    let mut flaresolverr = std::env::var("TANKOBON_FLARESOLVERR").ok().filter(|s| !s.is_empty());
    let (mut proxied, mut trusted, mut full, mut read) = (false, Vec::new(), Vec::new(), Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| format!("{a} needs a value\n{USAGE}"));
        match a.as_str() {
            "--listen" => listen = value()?,
            "--data" => data = PathBuf::from(value()?),
            "--library" => library = Some(PathBuf::from(value()?)),
            "--raw" => raw = Some(PathBuf::from(value()?)),
            "--bridge" => bridge = Some(PathBuf::from(value()?)),
            "--java" => java = PathBuf::from(value()?),
            "--flaresolverr" => flaresolverr = Some(value()?),
            "--auth" => {
                proxied = match value()?.as_str() {
                    "none" => false,
                    "proxy" => true,
                    other => return Err(format!("--auth is none or proxy, not {other:?}")),
                }
            }
            "--trusted-proxy" => trusted.push(value()?.parse::<Cidr>()?),
            "--full-group" => full.push(value()?),
            "--read-group" => read.push(value()?),
            other => return Err(format!("unknown option {other}\n{USAGE}")),
        }
    }
    let auth = sign_in(proxied, trusted, full, read)?;
    eprintln!("signing in: {}", auth.describe());
    std::fs::create_dir_all(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    if let Some(folder) = std::env::var_os("TANKOBON_IMPORT_FROM").filter(|v| !v.is_empty()) {
        import_once(Path::new(&folder), &data);
    }
    let store = tankobon_store::Store::open(&data.join("tankobon.db")).map_err(|e| e.to_string())?;
    let library = library.unwrap_or_else(|| data.join("library"));
    std::fs::create_dir_all(&library).map_err(|e| format!("{}: {e}", library.display()))?;
    if let Some(r) = raw.as_ref().filter(|r| !r.is_dir()) {
        return Err(format!("--raw {}: no such folder", r.display()));
    }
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
    let ignore = std::env::var("TANKOBON_IGNORE").unwrap_or_default();
    let ignore = ignore.split(',').map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned).collect();
    let state = tankobon_server::AppState::new(store, library, data.join("cache").join("pages"))
        .with_bridge(cfg, bridge_data, data.join("cache").join("repos"))
        .with_default_repos(default_repos)
        .with_ignored(ignore)
        .with_raw(raw, data.join("cache").join("prepare"))
        .with_auth(auth);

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
        tankobon_server::prepare::start(state.clone());
        let listener = tokio::net::TcpListener::bind(&listen).await.map_err(|e| format!("{listen}: {e}"))?;
        eprintln!("tankobon {} listening on http://{listen}", env!("CARGO_PKG_VERSION"));
        // The peer's address is what `--trusted-proxy` checks.
        let (tell, mut told) = tokio::sync::watch::channel(false);
        let server = axum::serve(listener, tankobon_server::router(state).into_make_service_with_connect_info::<std::net::SocketAddr>())
            .with_graceful_shutdown(async move {
                told_to_stop().await;
                let _ = tell.send(true);
            });
        tokio::select! {
            r = async { server.await } => r.map_err(|e| e.to_string()),
            // Open pages listen for events without end: they do not hold the server back for long.
            () = async {
                let _ = told.wait_for(|t| *t).await;
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            } => Ok(()),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_backup_is_imported_once() {
        let d = tempfile::tempdir().expect("dir");
        let (from, data) = (d.path().join("backups"), d.path().join("data"));
        std::fs::create_dir_all(&from).expect("mkdir");
        std::fs::create_dir_all(&data).expect("mkdir");
        assert_eq!(newest_backup(&from).expect("read"), None);
        let day = |n: u64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(n * 86400);
        for (name, at) in [("b.tachibk", 9), ("a.tachibk", 10), ("z.txt", 11)] {
            let f = std::fs::File::create(from.join(name)).expect("create");
            f.set_modified(day(at)).expect("time");
        }
        assert_eq!(newest_backup(&from).expect("read"), Some(from.join("a.tachibk")));
        // Empty files are no backups: no mark, so the next start tries again.
        std::fs::write(from.join("a.tachibk"), b"junk").expect("write");
        import_once(&from, &data);
        assert!(!data.join("imported-from").exists());
    }

    #[test]
    fn a_proxy_must_be_named_and_groups_have_defaults() {
        let from = || vec!["10.0.0.1".parse::<Cidr>().expect("cidr")];
        assert!(matches!(sign_in(false, vec![], vec![], vec![]), Ok(Auth::Open)));
        assert!(sign_in(true, vec![], vec![], vec![]).is_err(), "anyone could send the headers");
        assert!(sign_in(false, from(), vec![], vec![]).is_err(), "typed, but would do nothing");
        let Ok(Auth::Proxy(p)) = sign_in(true, from(), vec!["admin".into()], vec![]) else { panic!("proxy") };
        assert_eq!((p.full, p.read), (vec!["admin".to_owned()], vec!["tankobon-guest".to_owned()]));
    }
}
