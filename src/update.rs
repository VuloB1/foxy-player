//! Auto-actualización desde los releases de GitHub.
//!
//! Al abrir, chequea (en segundo plano) si hay una versión más nueva que la
//! compilada; si la hay, la UI avisa y ofrece instalarla desde Ayuda. Al
//! instalar: descarga el instalador del release, verifica su SHA-256 contra
//! el que publica GitHub y lo ejecuta (Inno Setup ya cierra la app por
//! CloseApplications=yes, y la UI sale justo después de lanzarlo).

use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::tools;

pub enum UpdateEvent {
    /// Hay una versión más nueva lista para descargar e instalar
    Available { version: String, url: String, digest: String },
    /// No hay nada más nuevo (el bool: fue una búsqueda manual del usuario)
    UpToDate(bool),
    /// El instalador ya está descargado y verificado, listo para ejecutar
    Ready(PathBuf),
    /// Fallo al buscar o descargar (el bool: avisar aunque sea en silencio)
    Failed(String, bool),
}

static EVENTS: Mutex<Vec<UpdateEvent>> = Mutex::new(Vec::new());
static BUSY: AtomicBool = AtomicBool::new(false);

const API_URL: &str = "https://api.github.com/repos/VuloB1/foxy-player/releases/latest";

fn push(e: UpdateEvent) {
    if let Ok(mut q) = EVENTS.lock() {
        q.push(e);
    }
}

pub fn take_events() -> Vec<UpdateEvent> {
    EVENTS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

/// URL y SHA-256 del instalador (FoxyPlayer-Setup-*.exe) dentro del JSON del release.
/// GitHub pone `digest` antes o después de `browser_download_url` según el serializador.
fn setup_asset(json: &str) -> Option<(String, String)> {
    let mut from = 0;
    while let Some(rel) = json[from..].find("\"browser_download_url\"") {
        let pos = from + rel;
        let rest = &json[pos..];
        let url = tools::value_after(rest, "\"browser_download_url\"")?;
        if url.contains("FoxyPlayer-Setup-") && url.ends_with(".exe") {
            let digest = digest_near(json, pos)?;
            return Some((url, digest));
        }
        from = pos + 24;
    }
    None
}

fn digest_near(json: &str, url_pos: usize) -> Option<String> {
    let before = &json[url_pos.saturating_sub(800)..url_pos];
    if let Some(i) = before.rfind("\"digest\"") {
        return tools::parse_sha256(&tools::value_after(&before[i..], "\"digest\"")?);
    }
    let after_end = (url_pos + 400).min(json.len());
    tools::parse_sha256(&tools::value_after(&json[url_pos..after_end], "\"digest\"")?)
}

fn version_nums(v: &str) -> Vec<u64> {
    v.trim_start_matches('v')
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap_or(0))
        .collect()
}

fn is_newer(tag: &str, current: &str) -> bool {
    let (a, b) = (version_nums(tag), version_nums(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// Último release de GitHub: Some si es más nuevo que esta compilación.
fn latest() -> Result<Option<(String, String, String)>, String> {
    let json = tools::github_json(API_URL)?;
    let tag = tools::value_after(&json, "\"tag_name\"").ok_or("la respuesta de GitHub no trae versión")?;
    if !is_newer(&tag, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let (url, digest) = setup_asset(&json).ok_or("el release no trae el instalador con SHA-256")?;
    Ok(Some((tag.trim_start_matches('v').to_string(), url, digest)))
}

/// Busca una versión nueva en segundo plano. En silencio al abrir (manual=false):
/// solo se avisa si de verdad hay algo nuevo.
pub fn check_in_background(manual: bool) {
    if BUSY.swap(true, Ordering::SeqCst) {
        if manual {
            push(UpdateEvent::Failed("Ya hay una búsqueda en curso".into(), true));
        }
        return;
    }
    std::thread::spawn(move || {
        let event = match latest() {
            Ok(Some((version, url, digest))) => UpdateEvent::Available { version, url, digest },
            Ok(None) => UpdateEvent::UpToDate(manual),
            Err(e) => UpdateEvent::Failed(e, manual),
        };
        BUSY.store(false, Ordering::SeqCst);
        push(event);
    });
}

/// Descarga el instalador en segundo plano y, si el SHA-256 coincide, avisa
/// con Ready para que la UI lo ejecute y salga.
pub fn install_in_background(version: &str, url: &str, digest: &str) {
    if BUSY.swap(true, Ordering::SeqCst) {
        push(UpdateEvent::Failed("Ya hay una descarga en curso".into(), true));
        return;
    }
    let (version, url, digest) = (version.to_string(), url.to_string(), digest.to_string());
    std::thread::spawn(move || {
        let dest = std::env::temp_dir().join(format!("FoxyPlayer-Setup-{version}.exe"));
        let result = tools::download(&url, &dest).and_then(|()| {
            tools::sha256_ok(&dest, &digest).map_err(|e| {
                let _ = std::fs::remove_file(&dest);
                e
            })?;
            Ok(dest)
        });
        BUSY.store(false, Ordering::SeqCst);
        push(match result {
            Ok(path) => UpdateEvent::Ready(path),
            Err(e) => UpdateEvent::Failed(format!("no se pudo descargar la actualización ({e})"), true),
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compara_versiones() {
        assert!(is_newer("v0.11.0", "0.10.0"));
        assert!(is_newer("1.0.0", "0.99.9"));
        assert!(!is_newer("v0.10.0", "0.10.0"));
        assert!(!is_newer("0.9.9", "0.10.0"));
    }

    #[test]
    fn extrae_tag_y_asset() {
        let json = r#"{"tag_name": "v0.11.0", "assets": [{"name": "x.zip", "browser_download_url": "https://e/x.zip"}, {"name": "FoxyPlayer-Setup-0.11.0.exe", "digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "browser_download_url": "https://e/FoxyPlayer-Setup-0.11.0.exe"}]}"#;
        assert_eq!(tools::value_after(json, "\"tag_name\"").as_deref(), Some("v0.11.0"));
        let (url, digest) = setup_asset(json).unwrap();
        assert!(url.ends_with("FoxyPlayer-Setup-0.11.0.exe"));
        assert_eq!(digest, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    }

    #[test]
    fn extrae_digest_aunque_vaya_despues_de_la_url() {
        let json = r#"{"browser_download_url":"https://e/FoxyPlayer-Setup-0.12.0.exe","digest":"sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}"#;
        let (_, digest) = setup_asset(json).unwrap();
        assert_eq!(digest, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    }

    #[test]
    fn rechaza_instalador_sin_sha256() {
        let json = r#"{"assets":[{"browser_download_url":"https://e/FoxyPlayer-Setup-0.11.0.exe"}]}"#;
        assert!(setup_asset(json).is_none());
    }

}
