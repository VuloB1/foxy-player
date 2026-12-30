//! Herramientas externas para reproducir enlaces: yt-dlp y Deno.
//!
//! Viven en %LOCALAPPDATA%\Foxy Player\tools (una carpeta donde se puede
//! escribir, así yt-dlp puede actualizarse solo). Si no están, se descargan la
//! primera vez que se abre un enlace; si el instalador las trajo, se copian ahí.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

pub enum ToolEvent {
    /// Las herramientas están listas para usarse
    Ready,
    Info(String),
    Failed(String),
}

static EVENTS: Mutex<Vec<ToolEvent>> = Mutex::new(Vec::new());
static BUSY: AtomicBool = AtomicBool::new(false);

const YTDLP_API: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const DENO_API: &str = "https://api.github.com/repos/denoland/deno/releases/latest";
const YTDLP_ASSET: &str = "yt-dlp.exe";
const DENO_ASSET: &str = "deno-x86_64-pc-windows-msvc.zip";

fn push(e: ToolEvent) {
    if let Ok(mut q) = EVENTS.lock() {
        q.push(e);
    }
}

pub fn take_events() -> Vec<ToolEvent> {
    EVENTS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

pub fn tools_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Foxy Player")
        .join("tools")
}

pub fn ytdlp_path() -> PathBuf {
    tools_dir().join("yt-dlp.exe")
}

pub fn deno_path() -> PathBuf {
    tools_dir().join("deno.exe")
}

pub fn ytdlp_ready() -> bool {
    ytdlp_path().exists()
}

pub fn deno_ready() -> bool {
    deno_path().exists()
}

/// Agrega la carpeta de herramientas al PATH de este programa, para que mpv
/// encuentre yt-dlp y yt-dlp encuentre Deno.
pub fn add_to_path() {
    let mut paths = vec![tools_dir()];
    if let Some(old) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&old));
    }
    if let Ok(joined) = std::env::join_paths(paths) {
        // Se llama una sola vez, al iniciar, antes de crear otros hilos
        unsafe { std::env::set_var("PATH", joined) };
    }
}

/// Copia a la carpeta de herramientas lo que haya traído el instalador.
pub fn adopt_bundled(app_dir: &Path) {
    let dir = tools_dir();
    let _ = std::fs::create_dir_all(&dir);
    for name in ["yt-dlp.exe", "deno.exe"] {
        let dest = dir.join(name);
        let src = app_dir.join(name);
        if !dest.exists() && src.exists() {
            let _ = std::fs::copy(&src, &dest);
        }
    }
}

#[cfg(windows)]
fn quiet(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

#[cfg(not(windows))]
fn quiet(cmd: &mut Command) -> &mut Command {
    cmd
}

pub(crate) fn run(cmd: &mut Command) -> Result<String, String> {
    let out = quiet(cmd).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err.lines().last().unwrap_or("error desconocido").to_string())
    }
}

/// Descarga un archivo con curl.exe (incluido en Windows 10 y 11).
pub(crate) fn download(url: &str, dest: &Path) -> Result<(), String> {
    let tmp = dest.with_extension("part");
    run(Command::new("curl.exe").args(["-L", "--fail", "--silent", "--show-error", "-o"]).arg(&tmp).arg(url))
        .map_err(|e| format!("no se pudo descargar ({e})"))?;
    if dest.exists() {
        std::fs::remove_file(dest).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())
}

pub(crate) fn github_json(url: &str) -> Result<String, String> {
    run(Command::new("curl.exe").args([
        "-L",
        "--fail",
        "--silent",
        "--show-error",
        "-H",
        "User-Agent: FoxyPlayer",
        "-H",
        "Accept: application/vnd.github+json",
        url,
    ]))
}

pub(crate) fn value_after(json: &str, key: &str) -> Option<String> {
    let rest = &json[json.find(key)? + key.len()..];
    let start = rest.find('"')?;
    let tail = &rest[start + 1..];
    Some(tail[..tail.find('"')?].to_string())
}

pub(crate) fn parse_sha256(raw: &str) -> Option<String> {
    let hex = raw.trim().trim_start_matches("sha256:").to_ascii_lowercase();
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

fn hash_from_certutil(out: &str) -> Option<String> {
    out.lines()
        .map(|line| line.chars().filter(|c| c.is_ascii_hexdigit()).collect::<String>().to_ascii_lowercase())
        .find(|h| h.len() == 64)
}

pub(crate) fn sha256_ok(path: &Path, expected: &str) -> Result<(), String> {
    let expected = parse_sha256(expected).ok_or("el SHA-256 publicado no es válido")?;
    let out = run(Command::new("certutil").args(["-hashfile"]).arg(path).arg("SHA256"))?;
    match hash_from_certutil(&out) {
        Some(got) if got == expected => Ok(()),
        _ => Err("el archivo descargado no coincide con el SHA-256 publicado".into()),
    }
}

/// URL y SHA-256 de un asset del release, buscado por nombre.
pub(crate) fn named_asset(json: &str, name: &str) -> Option<(String, String)> {
    let compact = format!("\"name\":\"{name}\"");
    let spaced = format!("\"name\": \"{name}\"");
    let pos = json.find(&compact).or_else(|| json.find(&spaced))?;
    let rest = &json[pos..];
    let end = rest[1..].find("\"name\":").map(|i| i + 1).unwrap_or(rest.len());
    let asset = &rest[..end];
    let url = value_after(asset, "\"browser_download_url\"")?;
    let digest = parse_sha256(&value_after(asset, "\"digest\"")?)?;
    Some((url, digest))
}

fn download_verified(api: &str, asset: &str, dest: &Path) -> Result<(), String> {
    let json = github_json(api)?;
    download_verified_json(&json, asset, dest)
}

fn download_verified_json(json: &str, asset: &str, dest: &Path) -> Result<(), String> {
    let (url, digest) = named_asset(json, asset).ok_or_else(|| format!("el release no trae {asset} con SHA-256"))?;
    let staging = dest.with_extension("new");
    download(&url, &staging)?;
    if let Err(e) = sha256_ok(&staging, &digest) {
        let _ = std::fs::remove_file(&staging);
        return Err(e);
    }
    if dest.exists() {
        std::fs::remove_file(dest).map_err(|e| format!("no se pudo reemplazar {} ({e})", dest.display()))?;
    }
    std::fs::rename(&staging, dest).map_err(|e| e.to_string())
}

/// Descarga yt-dlp y Deno en segundo plano (solo lo que falte).
pub fn download_in_background() {
    if BUSY.swap(true, Ordering::SeqCst) {
        return; // ya hay una descarga en curso
    }
    std::thread::spawn(|| {
        let result = (|| -> Result<(), String> {
            let dir = tools_dir();
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            if !ytdlp_ready() {
                download_verified(YTDLP_API, YTDLP_ASSET, &ytdlp_path())?;
            }
            if !deno_ready() {
                let zip = dir.join("deno.zip");
                download_verified(DENO_API, DENO_ASSET, &zip)?;
                // tar.exe viene con Windows 10 y 11; PowerShell como respaldo
                let unzipped = run(Command::new("tar.exe").arg("-xf").arg(&zip).arg("-C").arg(&dir)).or_else(|_| {
                    run(Command::new("powershell.exe").args(["-NoProfile", "-Command"]).arg(format!(
                        "Expand-Archive -Force -Path '{}' -DestinationPath '{}'",
                        zip.display(),
                        dir.display()
                    )))
                });
                let _ = std::fs::remove_file(&zip);
                unzipped.map_err(|e| format!("no se pudo descomprimir Deno ({e})"))?;
            }
            Ok(())
        })();
        BUSY.store(false, Ordering::SeqCst);
        push(match result {
            Ok(()) => ToolEvent::Ready,
            Err(e) => ToolEvent::Failed(e),
        });
    });
}

fn ytdlp_version() -> Option<String> {
    run(Command::new(ytdlp_path()).arg("--version")).ok().map(|s| s.trim().to_string())
}

fn update_ytdlp() -> Result<bool, String> {
    let json = github_json(YTDLP_API)?;
    let latest = value_after(&json, "\"tag_name\"").unwrap_or_default();
    if !latest.is_empty() && ytdlp_version().as_deref() == Some(latest.as_str()) {
        return Ok(false);
    }
    download_verified_json(&json, YTDLP_ASSET, &ytdlp_path())?;
    Ok(true)
}

/// Actualiza yt-dlp a la última versión (YouTube cambia seguido).
pub fn update_in_background() {
    if !ytdlp_ready() {
        push(ToolEvent::Failed("yt-dlp todavía no está instalado; abre un enlace primero".into()));
        return;
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let result = update_ytdlp();
        BUSY.store(false, Ordering::SeqCst);
        push(match result {
            Ok(false) => ToolEvent::Info("yt-dlp ya está en su última versión".into()),
            Ok(true) => ToolEvent::Info("yt-dlp actualizado".into()),
            Err(e) => ToolEvent::Failed(format!("no se pudo actualizar yt-dlp ({e})")),
        });
    });
}

pub fn is_youtube(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.contains("youtube.com") || u.contains("youtu.be")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extrae_asset_con_digest() {
        let json = r#"{"assets":[{"name":"yt-dlp.exe","digest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","browser_download_url":"https://e/yt-dlp.exe"},{"name":"other.zip","browser_download_url":"https://e/other.zip"}]}"#;
        let (url, digest) = named_asset(json, "yt-dlp.exe").unwrap();
        assert_eq!(url, "https://e/yt-dlp.exe");
        assert_eq!(digest, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert!(named_asset(json, "other.zip").is_none());
    }

    #[test]
    fn lee_hash_de_certutil() {
        let out = "SHA256 hash of file:\r\naa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa\r\nCertUtil: -hashfile command completed successfully.\r\n";
        assert_eq!(
            hash_from_certutil(out).as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
    }
}
