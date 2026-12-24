use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

mod resources;
mod web_shell;

const WASM_BINDGEN_VERSION: &str = "0.2.130";
const TRUNK_VERSION: &str = "0.21.14";
const TAILWIND_VERSION: &str = "v4.1.14";

const SW_TEMPLATE: &str = r#"/* PDF Studio offline service worker — generated at build time by pdf-studio-xtask (Pure Rust). */
const VERSION = '__VERSION__';
const PRECACHE_URLS = __PRECACHE__;
const PRECACHE = `pdf-studio-precache-${VERSION}`;
const RUNTIME = 'pdf-studio-runtime';
const APP_SHELL = '/index.html';
const CDN_HOSTS = new Set(['fonts.googleapis.com', 'fonts.gstatic.com', 'cdn.jsdelivr.net']);

self.addEventListener('install', (event) => {
  event.waitUntil(
    (async () => {
      const cache = await caches.open(PRECACHE);
      await Promise.all(
        ['/', APP_SHELL, ...PRECACHE_URLS].map((url) =>
          cache.add(new Request(url, { cache: 'reload' })).catch(() => undefined)
        )
      );
      await self.skipWaiting();
    })()
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      const names = await caches.keys();
      await Promise.all(
        names
          .filter((name) => name.startsWith('pdf-studio-precache-') && name !== PRECACHE)
          .map((name) => caches.delete(name))
      );
      await self.clients.claim();
    })()
  );
});

async function networkFirstNavigation(request) {
  try {
    const response = await fetch(request);
    if (response.ok) {
      const copy = response.clone();
      const cache = await caches.open(PRECACHE);
      await cache.put(APP_SHELL, copy);
    }
    return response;
  } catch {
    return (await caches.match(APP_SHELL)) || (await caches.match('/')) || Response.error();
  }
}

async function cacheFirst(request) {
  const cached = await caches.match(request, { ignoreSearch: true });
  if (cached) return cached;
  const response = await fetch(request);
  if (response.ok) {
    const copy = response.clone();
    const cache = await caches.open(RUNTIME);
    await cache.put(request, copy);
  }
  return response;
}

async function staleWhileRevalidate(request) {
  const cache = await caches.open(RUNTIME);
  const cached = await cache.match(request);
  const network = fetch(request)
    .then((response) => {
      if (response.ok || response.type === 'opaque') {
        const copy = response.clone();
        cache.put(request, copy);
      }
      return response;
    })
    .catch(() => cached);
  return cached || network;
}

self.addEventListener('fetch', (event) => {
  const { request } = event;
  if (request.method !== 'GET') return;
  const url = new URL(request.url);

  if (url.origin === self.location.origin) {
    if (url.pathname.startsWith('/api/') || url.pathname === '/sw.js') return;
    if (request.mode === 'navigate') {
      event.respondWith(networkFirstNavigation(request));
      return;
    }
    if (url.pathname.endsWith('.css') && !/[-.][A-Za-z0-9_]{8,}\.css$/.test(url.pathname)) {
      event.respondWith(
        fetch(request)
          .then((response) => {
            if (response.ok) {
              const copy = response.clone();
              caches.open(RUNTIME).then((cache) => cache.put(request, copy));
            }
            return response;
          })
          .catch(async () => (await caches.match(request, { ignoreSearch: true })) || Response.error())
      );
      return;
    }
    event.respondWith(cacheFirst(request));
    return;
  }

  if (CDN_HOSTS.has(url.hostname)) event.respondWith(staleWhileRevalidate(request));
});

let hasActiveBgJob = false;

self.addEventListener('message', (event) => {
  const data = event.data;
  if (!data || typeof data !== 'object') return;
  if (data.type === 'PDF_STUDIO_JOB_STATE') {
    hasActiveBgJob = Boolean(data.active);
  }
});

self.addEventListener('sync', (event) => {
  if (event.tag === 'pdf-studio-resume-jobs') {
    event.waitUntil(
      self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((clients) => {
        for (const client of clients) {
          client.postMessage({ type: 'PDF_STUDIO_RESUME_JOBS', active: hasActiveBgJob });
        }
      })
    );
  }
});
"#;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("crates/pdf-studio-xtask must reside two levels below workspace root")
        .to_path_buf()
}

fn parse_dotenv_content(content: &str, out: &mut BTreeMap<String, String>) {
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map(str::trim).unwrap_or(line);
        let Some((key_raw, val_raw)) = line.split_once('=') else {
            continue;
        };
        let key = key_raw.trim();
        if key.is_empty() || out.contains_key(key) {
            continue;
        }
        let mut val = val_raw.trim().to_string();
        if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            val = val[1..val.len() - 1].to_string();
        }
        out.insert(key.to_string(), val);
    }
}

fn build_env_map(root: &Path) -> BTreeMap<String, String> {
    let mut map: BTreeMap<String, String> = env::vars().collect();
    for name in [".env.development.local", ".env.local", ".env"] {
        let path = root.join(name);
        if let Ok(content) = fs::read_to_string(path) {
            parse_dotenv_content(&content, &mut map);
        }
    }

    let bin = cargo_bin(&map);
    let existing_path = map.get("PATH").map(String::as_str).unwrap_or_default();
    let mut paths: Vec<_> = env::split_paths(existing_path).collect();
    if !paths.contains(&bin) {
        paths.insert(0, bin);
        if let Ok(path) = env::join_paths(paths) {
            map.insert("PATH".to_string(), path.to_string_lossy().into_owned());
        }
    }

    let supa_url = map
        .get("VITE_SUPABASE_URL")
        .or_else(|| map.get("NEXT_PUBLIC_SUPABASE_URL"))
        .or_else(|| map.get("SUPABASE_URL"))
        .cloned()
        .unwrap_or_default();
    map.insert("VITE_SUPABASE_URL".to_string(), supa_url);

    let supa_anon = map
        .get("VITE_SUPABASE_ANON_KEY")
        .or_else(|| map.get("NEXT_PUBLIC_SUPABASE_ANON_KEY"))
        .or_else(|| map.get("SUPABASE_ANON_KEY"))
        .cloned()
        .unwrap_or_default();
    map.insert("VITE_SUPABASE_ANON_KEY".to_string(), supa_anon);

    let r2_worker_url = map
        .get("VITE_R2_WORKER_URL")
        .or_else(|| map.get("NEXT_PUBLIC_R2_WORKER_URL"))
        .or_else(|| map.get("R2_WORKER_URL"))
        .cloned()
        .unwrap_or_default();
    map.insert("VITE_R2_WORKER_URL".to_string(), r2_worker_url);

    let google_client_id = map
        .get("VITE_GOOGLE_CLIENT_ID")
        .or_else(|| map.get("NEXT_PUBLIC_GOOGLE_CLIENT_ID"))
        .or_else(|| map.get("GOOGLE_CLIENT_ID"))
        .cloned()
        .unwrap_or_default();
    map.insert("VITE_GOOGLE_CLIENT_ID".to_string(), google_client_id);

    let onedrive_client_id = map
        .get("VITE_ONEDRIVE_CLIENT_ID")
        .or_else(|| map.get("NEXT_PUBLIC_ONEDRIVE_CLIENT_ID"))
        .or_else(|| map.get("ONEDRIVE_CLIENT_ID"))
        .cloned()
        .unwrap_or_default();
    map.insert("VITE_ONEDRIVE_CLIENT_ID".to_string(), onedrive_client_id);

    map.entry("PORT".to_string())
        .or_insert_with(|| "3000".to_string());
    map.insert(
        "PDF_STUDIO_DIST".to_string(),
        root.join("dist").to_string_lossy().into_owned(),
    );
    map
}

fn has_binary(cmd: &str, envs: &BTreeMap<String, String>) -> bool {
    Command::new(cmd)
        .arg("--version")
        .envs(envs)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn run_checked(
    program: &str,
    args: &[&str],
    cwd: &Path,
    envs: &BTreeMap<String, String>,
) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .envs(envs)
        .status()
        .map_err(|e| format!("Failed to spawn `{program}`: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Command `{program} {}` exited with {status}", args.join(" ")))
    }
}

fn cargo_bin(envs: &BTreeMap<String, String>) -> PathBuf {
    envs.get("CARGO_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(envs.get("HOME").map(String::as_str).unwrap_or("/root")).join(".cargo")
        })
        .join("bin")
}

fn install_tool(
    envs: &BTreeMap<String, String>,
    name: &str,
    url: &str,
    archive_member: Option<&str>,
) -> Result<(), String> {
    if has_binary(name, envs) {
        return Ok(());
    }
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err(format!("Install `{name}` and add it to PATH before continuing."));
    }
    let bin = cargo_bin(envs);
    let scratch = bin.join(format!(".pdf-studio-{name}-{}", std::process::id()));
    fs::create_dir_all(&scratch).map_err(|e| format!("Failed to create tool cache: {e}"))?;
    let result = (|| {
        println!("[xtask] Installing {name}...");
        let download = if archive_member.is_some() { "tool.tar.gz" } else { name };
        run_checked("curl", &["-fsSL", "--proto", "=https", "-o", download, url], &scratch, envs)?;
        let binary = if let Some(member) = archive_member {
            run_checked("tar", &["-xzf", download, "--", member], &scratch, envs)?;
            scratch.join(member)
        } else {
            run_checked("chmod", &["+x", name], &scratch, envs)?;
            scratch.join(name)
        };
        fs::rename(binary, bin.join(name)).map_err(|e| format!("Failed to cache `{name}`: {e}"))?;
        if !has_binary(name, envs) {
            return Err(format!("`{name}` was downloaded but is not available on PATH."));
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(scratch);
    result
}

fn has_wasm_target(root: &Path, envs: &BTreeMap<String, String>) -> bool {
    Command::new("rustup")
        .args(["target", "list", "--installed"])
        .current_dir(root)
        .envs(envs)
        .output()
        .map(|o| {
            o.status.success()
                && String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .any(|line| line.trim() == "wasm32-unknown-unknown")
        })
        .unwrap_or(false)
}

fn ensure_wasm_toolchain(root: &Path, envs: &BTreeMap<String, String>) -> Result<(), String> {
    if has_binary("rustup", envs) && !has_wasm_target(root, envs) {
        run_checked("rustup", &["target", "add", "wasm32-unknown-unknown"], root, envs)?;
    }
    let wasm_bindgen = format!("wasm-bindgen-{WASM_BINDGEN_VERSION}-x86_64-unknown-linux-musl");
    install_tool(
        envs,
        "wasm-bindgen",
        &format!("https://github.com/rustwasm/wasm-bindgen/releases/download/{WASM_BINDGEN_VERSION}/{wasm_bindgen}.tar.gz"),
        Some(&format!("{wasm_bindgen}/wasm-bindgen")),
    )?;
    install_tool(
        envs,
        "trunk",
        &format!("https://github.com/trunk-rs/trunk/releases/download/v{TRUNK_VERSION}/trunk-x86_64-unknown-linux-musl.tar.gz"),
        Some("trunk"),
    )
}

fn build_tailwind_css(root: &Path, envs: &BTreeMap<String, String>) -> Result<(), String> {
    install_tool(
        envs,
        "tailwindcss",
        &format!("https://github.com/tailwindlabs/tailwindcss/releases/download/{TAILWIND_VERSION}/tailwindcss-linux-x64"),
        None,
    )?;

    let web_dir = root.join("crates").join("pdf-studio-web");
    println!("[xtask] Compiling styles/index.css -> styles/tailwind.css...");
    run_checked(
        "tailwindcss",
        &["-i", "styles/index.css", "-o", "styles/tailwind.css", "--minify"],
        &web_dir,
        envs,
    )
}

fn collect_dist_urls(dir: &Path, prefix: &str, out: &mut Vec<String>) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    let entries = fs::read_dir(dir).map_err(|e| format!("Failed reading {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = format!("{prefix}/{name}");
        let path = entry.path();
        if path.is_dir() {
            // Skip heavy static directories from upfront SW precache; they are cached lazily via cacheFirst on demand.
            if matches!(rel.as_str(), "/fonts" | "/papers" | "/models") {
                continue;
            }
            collect_dist_urls(&path, &rel, out)?;
        } else if !rel.ends_with(".map") && rel != "/index.html" && rel != "/sw.js" {
            out.push(rel.replace(' ', "%20"));
        }
    }
    Ok(())
}

fn generate_service_worker(dist_dir: &Path) -> Result<(), String> {
    let mut urls = Vec::new();
    collect_dist_urls(dist_dir, "", &mut urls)?;
    urls.sort();

    let mut hasher = Sha256::new();
    hasher.update(urls.join("\n").as_bytes());
    let digest = hex::encode(hasher.finalize());
    let version = &digest[..12];

    let precache_json =
        serde_json::to_string(&urls).map_err(|e| format!("Failed serializing SW precache: {e}"))?;
    let sw_source = SW_TEMPLATE
        .replace("__VERSION__", version)
        .replace("__PRECACHE__", &precache_json);

    fs::write(dist_dir.join("sw.js"), sw_source)
        .map_err(|e| format!("Failed writing dist/sw.js: {e}"))
}

fn build_web(root: &Path, envs: &BTreeMap<String, String>, rebuild_css: bool) -> Result<(), String> {
    ensure_wasm_toolchain(root, envs)?;
    resources::emit_web(root)?;
    if rebuild_css {
        build_tailwind_css(root, envs)?;
    }

    let web_dir = root.join("crates").join("pdf-studio-web");
    println!("[xtask] Building pure-Rust Leptos WASM bundle into dist/ via Trunk...");
    // Preserve `target_features` custom section on the intermediate `.wasm` artifact so
    // `wasm-bindgen` accurately detects enabled Rust Wasm features (`reference-types`,
    // `multivalue`) before emitting the stripped `*_bg.wasm` output.
    let mut wasm_envs = envs.clone();
    wasm_envs.insert("CARGO_PROFILE_RELEASE_STRIP".to_string(), "none".to_string());
    // Avoid LLVM's Wasm bitcode reader failing on linking symbols during ThinLTO.
    wasm_envs.insert("CARGO_PROFILE_RELEASE_LTO".to_string(), "off".to_string());
    run_checked("trunk", &["build", "--release", "--locked"], &web_dir, &wasm_envs)?;

    let dist_dir = root.join("dist");
    generate_service_worker(&dist_dir)?;
    println!("[xtask] Pure-Rust WASM build complete in dist/");
    Ok(())
}

fn has_wasm_bundle(dist_dir: &Path) -> bool {
    if !dist_dir.join("index.html").exists() {
        return false;
    }
    fs::read_dir(dist_dir)
        .ok()
        .map(|entries| {
            entries
                .flatten()
                .any(|e| e.path().extension().and_then(|s| s.to_str()) == Some("wasm"))
        })
        .unwrap_or(false)
}

fn run_server(root: &Path, envs: &BTreeMap<String, String>) -> Result<(), String> {
    let release_bin = root.join("target").join("release").join("pdf-studio-server");
    let port = envs.get("PORT").map(String::as_str).unwrap_or("3000");
    println!("[xtask] Starting pure-Rust Axum server (pdf-studio-server) on port {port}...");
    if release_bin.exists() {
        let bin_str = release_bin.to_string_lossy().into_owned();
        run_checked(&bin_str, &[], root, envs)
    } else {
        run_checked(
            "cargo",
            &["run", "--release", "-p", "pdf-studio-server"],
            root,
            envs,
        )
    }
}

fn run_checks(root: &Path, envs: &BTreeMap<String, String>) -> Result<(), String> {
    let mut strict_envs = envs.clone();
    strict_envs.insert("RUSTFLAGS".to_string(), "-D warnings".to_string());
    println!("[xtask] Checking wasm32-unknown-unknown target for pdf-studio-web...");
    run_checked(
        "cargo",
        &[
            "check",
            "--target",
            "wasm32-unknown-unknown",
            "-p",
            "pdf-studio-web",
        ],
        root,
        &strict_envs,
    )?;
    println!("[xtask] Running strict workspace unit & integration tests...");
    run_checked(
        "cargo",
        &["test", "--workspace", "--exclude", "pdf-studio-web"],
        root,
        &strict_envs,
    )
}

fn main() -> ExitCode {
    let root = workspace_root();
    let envs = build_env_map(&root);
    let args: Vec<String> = env::args().skip(1).collect();
    let subcmd = args.first().map(String::as_str).unwrap_or("help");
    let has_flag = |flag: &str| args.iter().any(|a| a == flag);

    let result = match subcmd {
        "build-web" => build_web(&root, &envs, has_flag("--rebuild-css")),
        "build-css" => resources::emit_web(&root)
            .and_then(|()| build_tailwind_css(&root, &envs))
            .and_then(|()| resources::save_tailwind_snapshot(&root)),
        "export-sql" => resources::export_sql(&root),
        "build" => build_web(&root, &envs, has_flag("--rebuild-css")).and_then(|()| {
            run_checked(
                "cargo",
                &["build", "--release", "-p", "pdf-studio-server"],
                &root,
                &envs,
            )
        }),
        "dev" => {
            let dist_dir = root.join("dist");
            if !has_wasm_bundle(&dist_dir) || has_flag("--rebuild") {
                if let Err(e) = build_web(&root, &envs, has_flag("--rebuild-css")) {
                    eprintln!("[xtask] Error: {e}");
                    return ExitCode::FAILURE;
                }
            }
            run_server(&root, &envs)
        }
        "start" => run_server(&root, &envs),
        "check" => run_checks(&root, &envs),
        "clean" => fs::remove_dir_all(root.join("dist"))
            .or_else(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(e)
                }
            })
            .map_err(|e| format!("Failed cleaning dist/: {e}")),
        _ => {
            println!(
                "Usage: cargo xtask <command>\n\nCommands:\n  dev [--rebuild]         Build WASM if needed and start pure-Rust Axum server\n  build-web [--rebuild-css] Build Leptos WASM bundle + sw.js into dist/\n  build-css               Refresh the Rust Tailwind stylesheet snapshot\n  export-sql              Generate Supabase provisioning SQL in target/supabase-sql/\n  build                   Build both dist/ WASM bundle and release pdf-studio-server\n  start                   Start release pdf-studio-server serving dist/\n  check                   Run strict warning-free wasm32 check + workspace cargo test\n  clean                   Remove dist/"
            );
            Ok(())
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("[xtask] {err}");
            ExitCode::FAILURE
        }
    }
}
