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
    let i = list.iter().position(|p| p.file_name().is_some_and(|n| names_eq(n, name)))?;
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

fn names_eq(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn sibling_ignora_mayusculas_y_respeta_el_orden() {
        let dir = std::env::temp_dir().join(format!("foxy-files-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("b.mkv"), []).unwrap();
        fs::write(dir.join("A.mp4"), []).unwrap();
        fs::write(dir.join("c.txt"), []).unwrap();
        fs::write(dir.join("C.mkv"), []).unwrap();
        let current = dir.join("a.mp4");
        assert_eq!(sibling(&current, true).unwrap().file_name().unwrap(), "b.mkv");
        assert_eq!(sibling(&dir.join("C.mkv"), true), None);
        assert_eq!(sibling(&dir.join("b.mkv"), false).unwrap().file_name().unwrap(), "A.mp4");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tiempo_y_enlaces() {
        assert_eq!(fmt_time(75.9), "01:15");
        assert_eq!(fmt_time(3661.0), "1:01:01");
        assert!(is_url(" HTTPS://youtu.be/x "));
        assert!(!is_url("C:\\video.mkv"));
        assert!(is_media(Path::new("Clip.MKV")));
        assert!(is_subtitle(Path::new("sub.ASS")));
    }
}
