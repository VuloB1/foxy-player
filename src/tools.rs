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

const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const DENO_URL: &str = "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip";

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
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())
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
                download(YTDLP_URL, &ytdlp_path())?;
            }
            if !deno_ready() {
                let zip = dir.join("deno.zip");
                download(DENO_URL, &zip)?;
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
        let result = run(Command::new(ytdlp_path()).arg("-U"));
        BUSY.store(false, Ordering::SeqCst);
        push(match result {
            Ok(out) if out.to_lowercase().contains("up to date") => ToolEvent::Info("yt-dlp ya está en su última versión".into()),
            Ok(_) => ToolEvent::Info("yt-dlp actualizado".into()),
            Err(e) => ToolEvent::Failed(format!("no se pudo actualizar yt-dlp ({e})")),
        });
    });
}

pub fn is_youtube(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.contains("youtube.com") || u.contains("youtu.be")
}
