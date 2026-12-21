//! Miniaturas al pasar el mouse por la barra de búsqueda.
//!
//! Un segundo mpv, sin ventana, decodifica solo el fotograma clave más cercano
//! al instante pedido y lo escribe como imagen BGRA en un archivo temporal.
//! El mpv principal lo dibuja sobre el video con `overlay-add`, así que se ve
//! incluso encima de la ventana del video.

use libmpv2::Mpv;
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};

/// Tamaños disponibles (ancho, alto): pequeña, mediana y grande
pub const SIZES: [(i64, i64); 3] = [(160, 90), (208, 117), (256, 144)];

pub struct Thumbnailer {
    pub w: i64,
    pub h: i64,
    mpv: Mpv,
    file: PathBuf,
    loaded: RefCell<Option<String>>,
    last_seek: Cell<f64>,
    last_seek_at: Cell<Option<Instant>>,
    shown: Cell<Option<SystemTime>>,
}

impl Thumbnailer {
    pub fn new(w: i64, h: i64) -> Option<Self> {
        let file = std::env::temp_dir().join(format!("foxy-thumb-{}.bgra", std::process::id()));
        let _ = std::fs::remove_file(&file);
        // Tamaño fijo con barras negras: el codificador no admite cambiar de tamaño a mitad
        let vf = format!(
            "lavfi=[scale=w={w}:h={h}:force_original_aspect_ratio=decrease,\
             pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,format=bgra]"
        );
        let out = file.to_string_lossy().into_owned();
        let mpv = Mpv::with_initializer(|init| {
            let options = [
                ("config", "no"),
                ("terminal", "no"),
                ("msg-level", "all=no"),
                ("idle", "yes"),
                ("pause", "yes"),
                ("keep-open", "always"),
                ("load-scripts", "no"),
                ("osc", "no"),
                ("ytdl", "no"),
                ("aid", "no"),
                ("sid", "no"),
                ("hr-seek", "no"),
                ("hwdec", "no"),
                ("vd-lavc-fast", "yes"),
                ("vd-lavc-skiploopfilter", "all"),
                ("vd-lavc-threads", "2"),
                ("demuxer-readahead-secs", "0"),
                ("sws-scaler", "fast-bilinear"),
                ("vf", vf.as_str()),
                // Modo de codificación: cada fotograma se guarda sobre el mismo archivo
                ("ovc", "rawvideo"),
                ("of", "image2"),
                ("ofopts", "update=1,atomic_writing=1"),
                ("o", out.as_str()),
            ];
            for (k, v) in options {
                if let Err(e) = init.set_property(k, v) {
                    eprintln!("miniaturas: opción {k} ignorada: {e:?}");
                }
            }
            Ok(())
        })
        .ok()?;
        Some(Self {
            w,
            h,
            mpv,
            file,
            loaded: RefCell::new(None),
            last_seek: Cell::new(-100.0),
            last_seek_at: Cell::new(None),
            shown: Cell::new(None),
        })
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Prepara el video del que se sacarán las miniaturas.
    pub fn load(&self, path: &str) {
        if self.loaded.borrow().as_deref() == Some(path) {
            return;
        }
        *self.loaded.borrow_mut() = Some(path.to_string());
        self.last_seek.set(-100.0);
        self.shown.set(None);
        let _ = std::fs::remove_file(&self.file);
        let _ = self.mpv.command("loadfile", &[path]);
    }

    /// Pide la miniatura del segundo `t` (con límite de frecuencia).
    pub fn request(&self, t: f64) {
        if (t - self.last_seek.get()).abs() < 0.75 {
            return;
        }
        if self.last_seek_at.get().is_some_and(|at| at.elapsed().as_millis() < 60) {
            return;
        }
        self.last_seek.set(t);
        self.last_seek_at.set(Some(Instant::now()));
        let _ = self.mpv.command("seek", &[&format!("{t:.2}"), "absolute+keyframes"]);
    }

    /// true si el archivo tiene un fotograma nuevo desde la última vez que se mostró.
    pub fn has_new_frame(&self) -> bool {
        let m = std::fs::metadata(&self.file).and_then(|m| m.modified()).ok();
        m.is_some() && m != self.shown.get()
    }

    pub fn mark_shown(&self) {
        self.shown.set(std::fs::metadata(&self.file).and_then(|m| m.modified()).ok());
    }

    pub fn ready(&self) -> bool {
        self.file.exists()
    }
}

impl Drop for Thumbnailer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}
