//! Medición de tiempos para diagnosticar lentitud al abrir o cerrar.
//! Solo escribe si la variable de entorno FOXY_TRACE está definida
//! (PowerShell: `$env:FOXY_TRACE=1; .\\foxy-player.exe`).
//! El resultado queda en %APPDATA%\\Foxy Player\\trace.log

use std::{io::Write, sync::OnceLock, time::Instant};

static START: OnceLock<Instant> = OnceLock::new();
static ENABLED: OnceLock<bool> = OnceLock::new();

fn enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var_os("FOXY_TRACE").is_some())
}

pub fn start() {
    START.get_or_init(Instant::now);
    if enabled() {
        if let Some(dir) = std::env::var_os("APPDATA") {
            let dir = std::path::Path::new(&dir).join("Foxy Player");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("trace.log"), "");
        }
    }
}

pub fn mark(label: &str) {
    if !enabled() {
        return;
    }
    let ms = START.get().map_or(0, |s| s.elapsed().as_millis());
    if let Some(dir) = std::env::var_os("APPDATA") {
        let path = std::path::Path::new(&dir).join("Foxy Player").join("trace.log");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "[+{ms:>5} ms] {label}");
        }
    }
}
