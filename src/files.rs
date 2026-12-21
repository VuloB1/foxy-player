use std::path::{Path, PathBuf};

pub const MEDIA_EXTS: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "webm", "wmv", "flv", "m4v", "ts", "m2ts", "mpg", "mpeg",
    "ogv", "3gp", "mp3", "flac", "m4a", "opus", "ogg", "wav",
];

pub fn is_media(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| MEDIA_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Archivos de video y audio de una carpeta, ordenados por nombre.
pub fn folder_list(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut list: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && is_media(p))
        .collect();
    list.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    list
}

/// Archivo siguiente/anterior en la misma carpeta (como PageUp/PageDown en MPC-HC).
pub fn sibling(current: &Path, forward: bool) -> Option<PathBuf> {
    let name = current.file_name()?;
    let list = folder_list(current.parent()?);
    let i = list.iter().position(|p| p.file_name() == Some(name))?;
    let j = if forward { i + 1 } else { i.checked_sub(1)? };
    list.get(j).cloned()
}

pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

pub const SUB_EXTS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "sup"];

pub fn is_subtitle(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| SUB_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn is_url(s: &str) -> bool {
    let s = s.trim().to_ascii_lowercase();
    s.starts_with("http://") || s.starts_with("https://")
}
