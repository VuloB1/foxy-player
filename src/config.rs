//! Configuración persistente en %APPDATA%\Foxy Player\config.txt

use std::{fs, path::PathBuf};

const MAX_RECENT: usize = 10;

#[derive(Clone)]
pub struct Config {
    pub volume: f64,
    pub muted: bool,
    pub show_status: bool,
    pub show_playlist: bool,
    pub auto_next: bool,
    pub on_top: bool,
    /// Idiomas preferidos (códigos de mpv, ej. "spa,es"); vacío = el del archivo
    pub audio_lang: String,
    pub sub_lang: String,
    pub sub_scale: f64,
    pub smooth: bool,
    /// 0 = desactivado, 1 = rápido, 2 = calidad
    pub anime4k: u8,
    pub normalize: bool,
    pub hwdec: bool,
    /// Miniaturas de la barra: 0 = no, 1 = pequeñas, 2 = medianas, 3 = grandes
    pub thumb_size: u8,
    /// Directos (Twitch, etc.): empezar más cerca del borde de la transmisión
    pub live_low_latency: bool,
    /// Última posición y tamaño de la ventana: x, y, ancho, alto (píxeles lógicos)
    pub window: Option<(f32, f32, f32, f32)>,
    /// Nitidez estilo FSR (RCAS): 0 = desactivada, hasta 100 %
    pub sharpen: u8,
    pub window_maximized: bool,
    pub recent: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            volume: 100.0,
            muted: false,
            show_status: true,
            show_playlist: false,
            auto_next: true,
            on_top: false,
            audio_lang: String::new(),
            sub_lang: "spa,es,es-419".into(),
            sub_scale: 1.0,
            smooth: false,
            anime4k: 0,
            normalize: false,
            hwdec: true,
            thumb_size: 1,
            live_low_latency: true,
            window: None,
            sharpen: 0,
            window_maximized: false,
            recent: Vec::new(),
        }
    }
}

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Foxy Player").join("config.txt"))
}

impl Config {
    pub fn load() -> Self {
        let mut c = Self::default();
        let Some(text) = path().and_then(|p| fs::read_to_string(p).ok()) else { return c };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let v = value.trim();
            let flag = v == "true";
            match key.trim() {
                "volume" => c.volume = v.parse().unwrap_or(c.volume),
                "muted" => c.muted = flag,
                "show_status" => c.show_status = flag,
                "show_playlist" => c.show_playlist = flag,
                "auto_next" => c.auto_next = flag,
                "on_top" => c.on_top = flag,
                "audio_lang" => c.audio_lang = v.to_string(),
                "sub_lang" => c.sub_lang = v.to_string(),
                "sub_scale" => c.sub_scale = v.parse().unwrap_or(c.sub_scale),
                "smooth" => c.smooth = flag,
                "anime4k" => c.anime4k = v.parse().unwrap_or(0).min(2),
                "normalize" => c.normalize = flag,
                "hwdec" => c.hwdec = flag,
                "window" => {
                    let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if let [x, y, w, h] = n[..] {
                        c.window = Some((x, y, w, h));
                    }
                }
                "sharpen" => c.sharpen = v.parse().unwrap_or(0).min(100),
                "window_maximized" => c.window_maximized = flag,
                "live_low_latency" => c.live_low_latency = flag,
                "thumb_size" => c.thumb_size = v.parse().unwrap_or(1).min(3),
                "recent" => c.recent.push(value.to_string()),
                _ => {}
            }
        }
        c.recent.truncate(MAX_RECENT);
        c
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let mut s = format!(
            "volume={}\nmuted={}\nshow_status={}\nshow_playlist={}\nauto_next={}\non_top={}\n\
             audio_lang={}\nsub_lang={}\nsub_scale={}\nsmooth={}\nanime4k={}\nnormalize={}\nhwdec={}\nthumb_size={}\nlive_low_latency={}\n",
            self.volume,
            self.muted,
            self.show_status,
            self.show_playlist,
            self.auto_next,
            self.on_top,
            self.audio_lang,
            self.sub_lang,
            self.sub_scale,
            self.smooth,
            self.anime4k,
            self.normalize,
            self.hwdec,
            self.thumb_size,
            self.live_low_latency
        );
        s.push_str(&format!("sharpen={}\n", self.sharpen));
        if let Some((x, y, w, h)) = self.window {
            s.push_str(&format!("window={x},{y},{w},{h}\nwindow_maximized={}\n", self.window_maximized));
        }
        for r in &self.recent {
            s.push_str(&format!("recent={r}\n"));
        }
        let _ = fs::write(p, s);
    }

    pub fn add_recent(&mut self, path: &str) {
        self.recent.retain(|r| r != path);
        self.recent.insert(0, path.to_string());
        self.recent.truncate(MAX_RECENT);
    }
}
