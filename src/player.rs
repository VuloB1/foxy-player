//! Envoltorio sobre libmpv: opciones, comandos y avisos OSD estilo MPC-HC.

use crate::{config::Config, files::{fmt_time, is_url}, thumbs::{SIZES, Thumbnailer}, tools};
use libmpv2::Mpv;
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const OPTIONS: &[(&str, &str)] = &[
    // Rendimiento y calidad
    ("vo", "gpu-next"),
    // Comportamiento
    ("idle", "yes"),
    ("force-window", "yes"),
    ("keep-open", "yes"),
    ("save-position-on-quit", "yes"),
    ("watch-later-options", "start"), // solo recordar la posición
    // La interfaz la maneja GPUI, no mpv
    ("osc", "no"),
    ("input-default-bindings", "no"),
    ("input-vo-keyboard", "no"),
    ("input-cursor", "no"),
    ("input-cursor-passthrough", "yes"),
    ("cursor-autohide", "no"),
    // OSD estilo MPC-HC
    ("osd-playing-msg", "${filename}"),
    ("osd-align-x", "left"),
    ("osd-align-y", "top"),
    ("osd-margin-x", "20"),
    ("osd-margin-y", "20"),
    ("osd-font", "Segoe UI"),
    ("osd-font-size", "36"),
    ("osd-color", "#FFFFFFFF"),
    ("osd-border-style", "background-box"),
    ("osd-back-color", "#C0303030"),
    ("osd-duration", "1500"),
    ("volume-max", "200"),
    // Menos scripts internos que cargar al arrancar (no usamos la consola ni las estadísticas de mpv)
    ("load-stats-overlay", "no"),
    ("load-osd-console", "no"),
    ("load-auto-profiles", "no"),
    ("load-select", "no"),
    ("msg-level", "all=warn,ytdl_hook=v"),
    ("screenshot-format", "png"),
];

#[derive(Clone, Default)]
pub struct Status {
    pub path: Option<String>,
    pub filename: Option<String>,
    /// Título para mostrar (nombre del archivo o título del video en línea)
    pub media_title: String,
    pub pos: f64,
    pub duration: f64,
    pub paused: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    /// Texto de la barra de estado: "En pausa  [H/W]  [HEVC 2560x1440]  [AAC 2.0]"
    pub info: String,
    /// Transmisión en vivo (enlace sin duración, como un directo de Twitch)
    pub live: bool,
    /// Segundos de video ya descargados por delante de lo que se está viendo
    pub live_lag: f64,
}

impl Status {
    /// "00:12 / 01:30", o "00:12 · En vivo" en los directos.
    pub fn time_label(&self) -> String {
        if self.live {
            format!("{} · En vivo", fmt_time(self.pos))
        } else {
            format!("{} / {}", fmt_time(self.pos), fmt_time(self.duration))
        }
    }
}

#[derive(Clone, Copy)]
pub enum TrackKind {
    Audio,
    Sub,
}

impl TrackKind {
    fn type_name(self) -> &'static str {
        match self {
            TrackKind::Audio => "audio",
            TrackKind::Sub => "sub",
        }
    }
    fn prop(self) -> &'static str {
        match self {
            TrackKind::Audio => "aid",
            TrackKind::Sub => "sid",
        }
    }
}

pub struct Track {
    pub id: i64,
    pub label: String,
    pub selected: bool,
}

impl Status {
    pub fn loaded(&self) -> bool {
        self.path.is_some()
    }

    /// true si la ventana tiene que redibujarse: cambió algo que se ve en la barra o el título.
    pub fn ui_differs(&self, other: &Status) -> bool {
        self.path != other.path
            || self.filename != other.filename
            || self.media_title != other.media_title
            || (self.pos - other.pos).abs() > 0.04
            || (self.duration - other.duration).abs() > 0.01
            || self.paused != other.paused
            || (self.volume - other.volume).abs() > 0.4
            || self.muted != other.muted
            || (self.speed - other.speed).abs() > 0.001
            || self.info != other.info
            || self.live != other.live
            || (self.live_lag - other.live_lag).abs() > 0.4
    }
}

pub struct Player {
    mpv: Mpv,
    /// Proporción (ancho/alto) del área de video, para ubicar textos en el OSD
    osd_aspect: Cell<f64>,
    osd_fullscreen: Cell<bool>,
    /// Margen inferior (en píxeles) que debe respetar el texto/miniatura sobre el video
    osd_margin: Cell<f64>,
    thumbs: RefCell<Option<Thumbnailer>>,
    /// Tamaño de miniatura pedido (0 = sin miniaturas); el segundo mpv se crea al usarlo
    thumb_want: Cell<u8>,
    thumb_failed: Cell<bool>,
    /// Posición (0..1) del mouse sobre la barra de búsqueda, si está encima
    hover: Cell<Option<f64>>,
    last_thumb_x: Cell<i64>,
    /// Texto de la barra de estado; se recalcula si cambia archivo/pausa/velocidad o pasa 1 s
    info_cache: RefCell<Option<(Option<String>, bool, u64, Instant, String)>>,
    /// Capítulos del archivo actual: (ruta, cantidad, lista)
    chapters_cache: RefCell<Option<(Option<String>, i64, Vec<(f64, String)>)>>,
    /// Últimas preferencias enviadas a mpv; evita releer valores con otro formato
    last_settings: RefCell<Vec<(&'static str, String)>>,
    /// Ruta y duración del archivo abierto; la vista previa no las pide a mpv en cada movimiento
    media_cache: RefCell<(Option<String>, f64)>,
    osd_px: Cell<(i64, i64)>,
}

/// Carpeta donde está el ejecutable (ahí van los shaders y yt-dlp)
pub fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

const ANIME4K_FAST: &[&str] = &[
    "Anime4K_Clamp_Highlights.glsl",
    "Anime4K_Restore_CNN_M.glsl",
    "Anime4K_Upscale_CNN_x2_M.glsl",
    "Anime4K_AutoDownscalePre_x2.glsl",
    "Anime4K_AutoDownscalePre_x4.glsl",
    "Anime4K_Upscale_CNN_x2_S.glsl",
];
const ANIME4K_HQ: &[&str] = &[
    "Anime4K_Clamp_Highlights.glsl",
    "Anime4K_Restore_CNN_VL.glsl",
    "Anime4K_Upscale_CNN_x2_VL.glsl",
    "Anime4K_AutoDownscalePre_x2.glsl",
    "Anime4K_AutoDownscalePre_x4.glsl",
    "Anime4K_Upscale_CNN_x2_M.glsl",
];

/// Shaders de Anime4K incluidos dentro del programa (se copian a %LOCALAPPDATA% al usarlos).
/// Plantilla del shader de nitidez (RCAS, de AMD FSR 1.0); se genera un archivo por nivel
const SHARPEN_TEMPLATE: &str = include_str!("../shaders/Foxy_RCAS.glsl");

const SHADERS: &[(&str, &str)] = &[
    ("Anime4K_Clamp_Highlights.glsl", include_str!("../shaders/Anime4K_Clamp_Highlights.glsl")),
    ("Anime4K_Restore_CNN_M.glsl", include_str!("../shaders/Anime4K_Restore_CNN_M.glsl")),
    ("Anime4K_Restore_CNN_VL.glsl", include_str!("../shaders/Anime4K_Restore_CNN_VL.glsl")),
    ("Anime4K_Upscale_CNN_x2_M.glsl", include_str!("../shaders/Anime4K_Upscale_CNN_x2_M.glsl")),
    ("Anime4K_Upscale_CNN_x2_S.glsl", include_str!("../shaders/Anime4K_Upscale_CNN_x2_S.glsl")),
    ("Anime4K_Upscale_CNN_x2_VL.glsl", include_str!("../shaders/Anime4K_Upscale_CNN_x2_VL.glsl")),
    ("Anime4K_AutoDownscalePre_x2.glsl", include_str!("../shaders/Anime4K_AutoDownscalePre_x2.glsl")),
    ("Anime4K_AutoDownscalePre_x4.glsl", include_str!("../shaders/Anime4K_AutoDownscalePre_x4.glsl")),
];

/// Carpeta de datos del programa (%APPDATA%\Foxy Player)
fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Foxy Player")
}

/// Escribe los shaders en disco (si faltan) y devuelve su carpeta.
fn shader_dir() -> std::io::Result<PathBuf> {
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Foxy Player")
        .join("shaders");
    std::fs::create_dir_all(&dir)?;
    for (name, source) in SHADERS {
        let path = dir.join(name);
        let up_to_date = std::fs::read_to_string(&path).ok().as_deref() == Some(*source);
        if !up_to_date {
            std::fs::write(&path, source)?;
        }
    }
    Ok(dir)
}

/// Opciones de mpv que dependen de las preferencias del usuario.
fn settings_options(c: &Config) -> Vec<(&'static str, String)> {
    let mut v = vec![
        ("alang", c.audio_lang.clone()),
        ("slang", c.sub_lang.clone()),
        ("sub-scale", c.sub_scale.to_string()),
        ("hwdec", if c.hwdec { "auto-safe" } else { "no" }.to_string()),
        // Movimiento fluido: interpolación sincronizada con la frecuencia del monitor
        ("video-sync", if c.smooth { "display-resample" } else { "audio" }.to_string()),
        ("interpolation", if c.smooth { "yes" } else { "no" }.to_string()),
        ("tscale", "oversample".to_string()),
        ("af", if c.normalize { "lavfi=[dynaudnorm=f=150:g=15:p=0.9]" } else { "" }.to_string()),
        // Directos: empezar en el último segmento en lugar de tres atrás (al abrir la transmisión)
        ("demuxer-lavf-o", if c.live_low_latency { "live_start_index=-1" } else { "" }.to_string()),
    ];
    if let Ok(shaders) = shaders_value(c.anime4k, c.sharpen) {
        v.push(("glsl-shaders", shaders));
    }
    v
}

/// Archivo del shader de nitidez para un porcentaje (se crea la primera vez que se usa).
fn sharpen_shader(dir: &Path, percent: u8) -> std::io::Result<PathBuf> {
    // Atenuación en pasos de FSR: 100 % = 0 (máxima nitidez), 0 % = 2 (mínima)
    let attenuation = (1.0 - percent.min(100) as f64 / 100.0) * 2.0;
    let path = dir.join(format!("Foxy_RCAS_{percent}.glsl"));
    let source = SHARPEN_TEMPLATE.replace("__ATT__", &format!("{attenuation:.3}"));
    if std::fs::read_to_string(&path).ok().as_deref() != Some(source.as_str()) {
        std::fs::write(&path, source)?;
    }
    Ok(path)
}

/// Lista de shaders (Anime4K y nitidez) para las preferencias dadas; vacía si no hay ninguno.
fn shaders_value(anime4k: u8, sharpen: u8) -> std::io::Result<String> {
    let anime: &[&str] = match anime4k {
        1 => ANIME4K_FAST,
        2 => ANIME4K_HQ,
        _ => &[],
    };
    if anime.is_empty() && sharpen == 0 {
        return Ok(String::new());
    }
    let dir = shader_dir()?;
    let mut list: Vec<String> = anime.iter().map(|f| dir.join(f).display().to_string()).collect();
    if sharpen > 0 {
        // La nitidez va al final: se aplica sobre la imagen ya escalada
        list.push(sharpen_shader(&dir, sharpen)?.display().to_string());
    }
    Ok(list.join(";"))
}

/// Opciones cuyo valor pedido cambió respecto de lo último aplicado.
fn changed_settings<'a>(
    prev: &[(&'static str, String)],
    next: &'a [(&'static str, String)],
) -> Vec<&'a (&'static str, String)> {
    next.iter()
        .filter(|(k, v)| prev.iter().find(|(pk, _)| pk == k).is_none_or(|(_, pv)| pv != v))
        .collect()
}

impl Player {
    pub fn new(wid: i64, config: &Config) -> anyhow::Result<Self> {
        // Copiar lo que traiga el instalador puede tardar (Deno pesa ~100 MB): en segundo plano
        std::thread::spawn(|| tools::adopt_bundled(&app_dir()));
        tools::add_to_path();
        let shots = screenshot_dir();
        let settings = settings_options(config);
        let mpv = Mpv::with_initializer(|init| {
            if wid != 0 {
                init.set_property("wid", wid)?;
            }
            // Al abrir, el volumen guardado nunca arranca amplificado
            init.set_property("volume", config.volume.min(100.0))?;
            init.set_property("mute", config.muted)?;
            // Caché de shaders en disco: los shaders compilados se reutilizan en el siguiente arranque
            let cache = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("Foxy Player")
                .join("cache");
            let _ = std::fs::create_dir_all(&cache);
            let _ = init.set_property("gpu-shader-cache-dir", &*cache.to_string_lossy());
            // Preferencias ya aplicadas desde el inicio (evita reconfigurar mpv después)
            for (k, v) in &settings {
                if let Err(e) = init.set_property(k, v.as_str()) {
                    eprintln!("mpv: preferencia {k}={v} ignorada: {e:?}");
                }
            }
            if let Some(dir) = &shots {
                let _ = std::fs::create_dir_all(dir);
                init.set_property("screenshot-directory", &*dir.to_string_lossy())?;
            }
            // Registro de mpv (útil para ver por qué falla un enlace)
            let data = data_dir();
            let _ = std::fs::create_dir_all(&data);
            let _ = init.set_property("log-file", &*data.join("mpv.log").to_string_lossy());
            // yt-dlp y Deno (que YouTube exige): viven en la carpeta de herramientas, que
            // también está en el PATH, así mpv los encuentra aunque se descarguen después
            let _ = init.set_property("ytdl", "yes");
            if tools::ytdlp_ready() {
                let opt = format!("ytdl_hook-ytdl_path={}", tools::ytdlp_path().display());
                let _ = init.set_property("script-opts", opt.as_str());
            }
            if tools::deno_ready() {
                let opt = format!("js-runtimes=deno:{}", tools::deno_path().display());
                let _ = init.set_property("ytdl-raw-options", opt.as_str());
            }
            for (k, v) in OPTIONS {
                // Una opción desconocida (mpv antiguo) no debe impedir el arranque
                if let Err(e) = init.set_property(k, *v) {
                    eprintln!("mpv: opción {k}={v} ignorada: {e:?}");
                }
            }
            Ok(())
        })
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        Ok(Self {
            mpv,
            osd_aspect: Cell::new(16.0 / 9.0),
            osd_fullscreen: Cell::new(false),
            osd_margin: Cell::new(10.0),
            thumbs: RefCell::new(None),
            thumb_want: Cell::new(config.thumb_size),
            thumb_failed: Cell::new(false),
            hover: Cell::new(None),
            last_thumb_x: Cell::new(i64::MIN),
            info_cache: RefCell::new(None),
            chapters_cache: RefCell::new(None),
            last_settings: RefCell::new(settings),
            media_cache: RefCell::new((None, 0.0)),
            osd_px: Cell::new((0, 0)),
        })
    }

    fn cmd(&self, name: &str, args: &[&str]) {
        if let Err(e) = self.mpv.command(name, args) {
            eprintln!("mpv: {name} {args:?} falló: {e:?}");
        }
    }

    pub fn osd(&self, text: &str) {
        self.cmd("show-text", &[text]);
    }

    pub fn status(&self) -> Status {
        let m = &self.mpv;
        let mut st = Status {
            path: m.get_property("path").ok(),
            filename: m.get_property("filename").ok(),
            media_title: m.get_property("media-title").unwrap_or_default(),
            pos: m.get_property("time-pos").unwrap_or(0.0),
            duration: m.get_property("duration").unwrap_or(0.0),
            paused: m.get_property("pause").unwrap_or(false),
            volume: m.get_property("volume").unwrap_or(100.0),
            muted: m.get_property("mute").unwrap_or(false),
            speed: m.get_property("speed").unwrap_or(1.0),
            info: String::new(),
            live: false,
            live_lag: 0.0,
        };
        st.live = st.path.as_deref().is_some_and(is_url) && st.duration <= 0.0 && st.pos > 0.0;
        if st.live {
            let cache_end: f64 = m.get_property("demuxer-cache-time").unwrap_or(0.0);
            st.live_lag = (cache_end - st.pos).max(0.0);
        }
        st.info = self.info(&st);
        *self.media_cache.borrow_mut() = (st.path.clone(), st.duration);
        st
    }

    fn info(&self, st: &Status) -> String {
        if !st.loaded() {
            return "Listo".into();
        }
        let speed_bits = st.speed.to_bits();
        if let Some((path, paused, speed, at, text)) = self.info_cache.borrow().as_ref() {
            if *path == st.path && *paused == st.paused && *speed == speed_bits && at.elapsed() < Duration::from_secs(1) {
                return text.clone();
            }
        }
        let text = self.info_fresh(st);
        *self.info_cache.borrow_mut() = Some((st.path.clone(), st.paused, speed_bits, Instant::now(), text.clone()));
        text
    }

    fn info_fresh(&self, st: &Status) -> String {
        let m = &self.mpv;
        let mut s = String::from(if st.paused { "En pausa" } else { "Reproduciendo" });
        let hw: String = m.get_property("hwdec-current").unwrap_or_default();
        if !hw.is_empty() && hw != "no" {
            s.push_str("  [H/W]");
        }
        if let Ok(codec) = m.get_property::<String>("video-format") {
            let w: i64 = m.get_property("video-params/w").unwrap_or(0);
            let h: i64 = m.get_property("video-params/h").unwrap_or(0);
            s.push_str(&format!("  [{} {w}x{h}]", codec.to_uppercase()));
        }
        if let Ok(codec) = m.get_property::<String>("audio-codec-name") {
            let ch = match m.get_property::<i64>("audio-params/channel-count").unwrap_or(0) {
                1 => "1.0".to_string(),
                2 => "2.0".to_string(),
                6 => "5.1".to_string(),
                8 => "7.1".to_string(),
                n => format!("{n}ch"),
            };
            s.push_str(&format!("  [{} {ch}]", codec.to_uppercase()));
        }
        if (st.speed - 1.0).abs() > 0.001 {
            s.push_str(&format!("  [{:.2}x]", st.speed));
        }
        if m.get_property::<bool>("interpolation").unwrap_or(false) {
            s.push_str("  [Fluido]");
        }
        let shaders: String = m.get_property("glsl-shaders").unwrap_or_default();
        if shaders.contains("Anime4K_") {
            s.push_str("  [Anime4K]");
        }
        if let Some(i) = shaders.find("Foxy_RCAS_") {
            let pct: String = shaders[i + 10..].chars().take_while(|c| c.is_ascii_digit()).collect();
            s.push_str(&format!("  [Nitidez {pct} %]"));
        }
        s
    }

    pub fn open(&self, path: &Path) {
        self.save_position();
        let p = path.to_string_lossy();
        self.cmd("loadfile", &[p.as_ref()]);
        let _ = self.mpv.set_property("pause", false);
    }

    pub fn save_position(&self) {
        if self.status().loaded() {
            self.cmd("write-watch-later-config", &[]);
        }
    }

    pub fn toggle_pause(&self) {
        let st = self.status();
        if !st.loaded() {
            return;
        }
        // Si el video ya terminó, "reproducir" lo empieza de nuevo
        let near_end = st.duration > 0.0 && st.pos >= st.duration - 0.25;
        if self.eof() || (st.paused && near_end) {
            self.cmd("seek", &["0", "absolute", "exact"]);
            let _ = self.mpv.set_property("pause", false);
            self.osd("Reproducir");
            return;
        }
        let _ = self.mpv.set_property("pause", !st.paused);
        self.osd(if st.paused { "Reproducir" } else { "Pausa" });
    }

    /// Como en MPC-HC: detener = pausar y volver al inicio.
    pub fn stop(&self) {
        if !self.status().loaded() {
            return;
        }
        let _ = self.mpv.set_property("pause", true);
        self.cmd("seek", &["0", "absolute"]);
        self.osd("Detener");
    }

    pub fn seek_by(&self, secs: f64) {
        let st = self.status();
        if !st.loaded() {
            return;
        }
        self.cmd("seek", &[&secs.to_string(), "relative"]);
        let t = (st.pos + secs).clamp(0.0, st.duration.max(0.0));
        self.osd(&format!("{} / {}", fmt_time(t), fmt_time(st.duration)));
    }

    pub fn seek_fraction(&self, f: f64, exact: bool) {
        let duration: f64 = self.mpv.get_property("duration").unwrap_or(0.0);
        if duration <= 0.0 {
            return;
        }
        // En el arrastre alcanza el fotograma clave: el seek exacto decodifica el GOP entero
        let flags = if exact { "absolute-percent+exact" } else { "absolute-percent+keyframes" };
        self.cmd("seek", &[&format!("{:.3}", f * 100.0), flags]);
        if exact {
            self.osd(&format!("{} / {}", fmt_time(f * duration), fmt_time(duration)));
        }
    }

    pub fn volume(&self) -> f64 {
        self.mpv.get_property("volume").unwrap_or(100.0)
    }

    /// Teclado: sube hasta 100 % como máximo (la amplificación es solo con la rueda).
    pub fn add_volume(&self, delta: f64) {
        let cur = self.volume();
        if delta > 0.0 && cur >= 99.5 {
            self.osd(&format!("Vol.: {cur:.0} %"));
            return;
        }
        let target = if delta > 0.0 { (cur + delta).min(100.0) } else { cur + delta };
        self.set_volume(target, 200.0);
    }

    pub fn set_volume(&self, v: f64, max: f64) {
        let v = v.clamp(0.0, max).round();
        let _ = self.mpv.set_property("volume", v);
        if v > 100.0 {
            self.osd(&format!("Vol.: {v:.0} %  (amplificado)"));
        } else {
            self.osd(&format!("Vol.: {v:.0} %"));
        }
    }

    pub fn toggle_mute(&self) {
        let muted = !self.status().muted;
        let _ = self.mpv.set_property("mute", muted);
        self.osd(if muted { "Silencio" } else { "Sonido activado" });
    }

    pub fn change_speed(&self, delta: f64) {
        let s = (self.status().speed + delta).clamp(0.25, 4.0);
        let _ = self.mpv.set_property("speed", s);
        self.osd(&format!("Velocidad: {s:.2}x"));
    }

    pub fn reset_speed(&self) {
        let _ = self.mpv.set_property("speed", 1.0);
        self.osd("Velocidad: normal");
    }

    pub fn frame_step(&self, forward: bool) {
        if self.status().loaded() {
            self.cmd(if forward { "frame-step" } else { "frame-back-step" }, &[]);
        }
    }

    pub fn eof(&self) -> bool {
        self.mpv.get_property("eof-reached").unwrap_or(false)
    }

    pub fn add_subtitle(&self, path: &Path) {
        let p = path.to_string_lossy();
        self.cmd("sub-add", &[p.as_ref(), "select"]);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.osd(&format!("Subtítulo: {name}"));
    }

    pub fn screenshot(&self) {
        if self.status().loaded() {
            self.cmd("screenshot", &[]);
            self.osd("Captura guardada en Imágenes › Foxy Player");
        }
    }

    /// Primera vez: fija el punto A; segunda: el B; tercera: lo quita.
    pub fn ab_loop(&self) {
        if !self.status().loaded() {
            return;
        }
        self.cmd("ab-loop", &[]);
        let a = self.mpv.get_property::<f64>("ab-loop-a").ok();
        let b = self.mpv.get_property::<f64>("ab-loop-b").ok();
        let text = match (a, b) {
            (Some(a), Some(b)) => format!("Bucle A-B: {} → {}", fmt_time(a), fmt_time(b)),
            (Some(a), None) => format!("Bucle A-B: inicio en {} (pulsa L otra vez para el final)", fmt_time(a)),
            _ => "Bucle A-B desactivado".to_string(),
        };
        self.osd(&text);
    }

    /// Cierra el archivo actual (guardando la posición).
    pub fn close(&self) {
        self.save_position();
        self.cmd("stop", &[]);
    }

    pub fn tracks(&self, kind: TrackKind) -> Vec<Track> {
        let m = &self.mpv;
        let count: i64 = m.get_property("track-list/count").unwrap_or(0);
        (0..count)
            .filter_map(|i| {
                let get = |key: &str| m.get_property::<String>(&format!("track-list/{i}/{key}")).ok();
                if get("type")? != kind.type_name() {
                    return None;
                }
                let id: i64 = m.get_property(&format!("track-list/{i}/id")).ok()?;
                let selected = m.get_property(&format!("track-list/{i}/selected")).unwrap_or(false);
                let mut parts: Vec<String> = [get("lang"), get("title")].into_iter().flatten().collect();
                if parts.is_empty() {
                    parts.extend(get("codec"));
                }
                let name = if parts.is_empty() { format!("Pista {id}") } else { parts.join(" - ") };
                Some(Track { id, label: format!("{id}: {name}"), selected })
            })
            .collect()
    }

    /// Cambia la pista de audio o subtítulos (`None` = desactivar).
    pub fn set_track(&self, kind: TrackKind, id: Option<i64>) {
        let _ = match id {
            Some(id) => self.mpv.set_property(kind.prop(), id),
            None => self.mpv.set_property(kind.prop(), "no"),
        };
        let title = match kind {
            TrackKind::Audio => "Audio",
            TrackKind::Sub => "Subtítulos",
        };
        let label = id
            .and_then(|id| self.tracks(kind).into_iter().find(|t| t.id == id))
            .map_or("desactivados".to_string(), |t| t.label);
        self.osd(&format!("{title}: {label}"));
    }

    // ---------- Reproducción ----------

    pub fn play(&self) {
        if self.status().paused {
            self.toggle_pause();
        }
    }

    pub fn pause(&self) {
        let st = self.status();
        if st.loaded() && !st.paused {
            self.toggle_pause();
        }
    }

    pub fn ytdlp_present(&self) -> bool {
        tools::ytdlp_ready()
    }

    /// true cuando mpv no tiene nada cargado.
    pub fn idle(&self) -> bool {
        self.mpv.get_property("idle-active").unwrap_or(true)
    }

    pub fn open_url(&self, url: &str) {
        self.save_position();
        self.cmd("loadfile", &[url]);
        let _ = self.mpv.set_property("pause", false);
        self.osd("Abriendo enlace...");
    }

    // ---------- Directos ----------

    /// Salta al borde de la transmisión sin reconectar (así no vuelven los anuncios de inicio).
    pub fn go_live(&self) {
        let st = self.status();
        if !st.live {
            return;
        }
        let cache_end: f64 = self.mpv.get_property("demuxer-cache-time").unwrap_or(0.0);
        if cache_end > st.pos + 1.5 {
            self.cmd("seek", &[&format!("{:.2}", cache_end - 1.0), "absolute+keyframes"]);
            self.osd("Saltando al directo");
        } else {
            self.osd("Ya estás en el borde de la transmisión (el resto es el retraso propio de Twitch)");
        }
    }

    /// Vuelve a abrir la transmisión desde cero (puede volver a mostrar anuncios de inicio).
    pub fn reload_stream(&self) {
        if let Some(path) = self.status().path {
            self.cmd("loadfile", &[&path]);
            let _ = self.mpv.set_property("pause", false);
            self.osd("Recargando transmisión...");
        }
    }

    // ---------- Preferencias ----------

    /// Aplica las opciones de la configuración a mpv.
    pub fn apply_settings(&self, c: &Config) {
        // Solo se tocan las opciones que cambiaron: reasignar los shaders o el
        // decodificador por hardware reinicia el renderizado
        let next = settings_options(c);
        for (k, v) in changed_settings(&self.last_settings.borrow(), &next) {
            let _ = self.mpv.set_property(k, v.as_str());
        }
        *self.last_settings.borrow_mut() = next;
        self.set_thumbnails(c.thumb_size);
    }

    /// 0 = sin miniaturas, 1 = pequeñas, 2 = medianas, 3 = grandes.
    /// El segundo mpv que las genera se crea recién la primera vez que se necesita.
    pub fn set_thumbnails(&self, level: u8) {
        if self.thumb_want.get() == level {
            return;
        }
        self.thumb_want.set(level);
        self.thumb_failed.set(false);
        self.hover_preview(None);
        *self.thumbs.borrow_mut() = None;
    }

    fn ensure_thumbnailer(&self) {
        let level = self.thumb_want.get();
        if level == 0 || self.thumb_failed.get() || self.thumbs.borrow().is_some() {
            return;
        }
        let (w, h) = SIZES[(level as usize - 1).min(SIZES.len() - 1)];
        let created = Thumbnailer::new(w, h);
        self.thumb_failed.set(created.is_none());
        *self.thumbs.borrow_mut() = created;
    }

    /// Borra los archivos temporales (se llama justo antes de salir).
    pub fn cleanup(&self) {
        if let Some(th) = self.thumbs.borrow().as_ref() {
            let _ = std::fs::remove_file(th.file());
        }
    }

    /// Avisa en pantalla del modo de Anime4K elegido (o del problema al preparar los shaders).
    pub fn announce_anime4k(&self, c: &Config) {
        if let Err(e) = shaders_value(c.anime4k, c.sharpen) {
            self.osd(&format!("Anime4K: no se pudieron preparar los shaders ({e})"));
            return;
        }
        self.osd(match c.anime4k {
            1 => "Anime4K: rápido",
            2 => "Anime4K: calidad",
            _ => "Anime4K: desactivado",
        });
    }

    /// Avisa del nivel de nitidez.
    pub fn announce_sharpen(&self, percent: u8) {
        if percent == 0 {
            self.osd("Nitidez: desactivada");
        } else {
            self.osd(&format!("Nitidez: {percent} %"));
        }
    }

    // ---------- Ajustes en vivo ----------

    fn get_f(&self, prop: &str) -> f64 {
        self.mpv.get_property(prop).unwrap_or(0.0)
    }

    pub fn sub_delay(&self, delta: f64) {
        let v = ((self.get_f("sub-delay") + delta) * 10.0).round() / 10.0;
        let _ = self.mpv.set_property("sub-delay", v);
        self.osd(&format!("Retraso de subtítulos: {:+.0} ms", v * 1000.0));
    }

    pub fn audio_delay(&self, delta: f64) {
        let v = ((self.get_f("audio-delay") + delta) * 10.0).round() / 10.0;
        let _ = self.mpv.set_property("audio-delay", v);
        self.osd(&format!("Retraso de audio: {:+.0} ms", v * 1000.0));
    }

    pub fn reset_delays(&self) {
        let _ = self.mpv.set_property("sub-delay", 0.0);
        let _ = self.mpv.set_property("audio-delay", 0.0);
        self.osd("Retrasos restablecidos");
    }

    /// Cambia el tamaño de subtítulos y devuelve el nuevo valor.
    pub fn sub_scale(&self, delta: f64) -> f64 {
        let v = ((self.get_f("sub-scale") + delta).clamp(0.5, 3.0) * 100.0).round() / 100.0;
        let _ = self.mpv.set_property("sub-scale", v);
        self.osd(&format!("Tamaño de subtítulos: {:.0} %", v * 100.0));
        v
    }

    /// Brillo, contraste o saturación (-100 a 100).
    pub fn adjust_image(&self, prop: &str, label: &str, delta: i64) {
        let cur: i64 = self.mpv.get_property(prop).unwrap_or(0);
        let v = (cur + delta).clamp(-100, 100);
        let _ = self.mpv.set_property(prop, v);
        self.osd(&format!("{label}: {v:+}"));
    }

    pub fn zoom(&self, delta: f64) {
        let v = ((self.get_f("video-zoom") + delta).clamp(-2.0, 2.0) * 10.0).round() / 10.0;
        let _ = self.mpv.set_property("video-zoom", v);
        self.osd(&format!("Zoom: {:.0} %", 2f64.powf(v) * 100.0));
    }

    pub fn rotate(&self) {
        let cur: i64 = self.mpv.get_property("video-rotate").unwrap_or(0);
        let v = (cur + 90) % 360;
        let _ = self.mpv.set_property("video-rotate", v);
        self.osd(&format!("Rotación: {v}°"));
    }

    /// "no" = automática; también "16:9", "4:3", etc.
    pub fn set_aspect(&self, aspect: &str) {
        let _ = self.mpv.set_property("video-aspect-override", aspect);
        self.osd(&format!("Relación de aspecto: {}", if aspect == "no" { "automática" } else { aspect }));
    }

    /// Rellena la pantalla recortando las barras negras.
    pub fn toggle_fill(&self) {
        let on = self.get_f("panscan") < 0.5;
        let _ = self.mpv.set_property("panscan", if on { 1.0 } else { 0.0 });
        self.osd(if on { "Rellenar pantalla: activado" } else { "Rellenar pantalla: desactivado" });
    }

    pub fn fill(&self) -> bool {
        self.get_f("panscan") >= 0.5
    }

    pub fn reset_image(&self) {
        for p in ["brightness", "contrast", "saturation", "video-rotate"] {
            let _ = self.mpv.set_property(p, 0i64);
        }
        let _ = self.mpv.set_property("video-zoom", 0.0);
        let _ = self.mpv.set_property("panscan", 0.0);
        let _ = self.mpv.set_property("video-aspect-override", "no");
        self.osd("Imagen restablecida");
    }

    // ---------- Capítulos ----------

    /// (inicio en segundos, título) de cada capítulo.
    pub fn chapters(&self) -> Vec<(f64, String)> {
        let path: Option<String> = self.mpv.get_property("path").ok();
        let n: i64 = self.mpv.get_property("chapter-list/count").unwrap_or(0);
        if let Some((cached_path, cached_n, list)) = self.chapters_cache.borrow().as_ref() {
            if *cached_path == path && *cached_n == n {
                return list.clone();
            }
        }
        let list: Vec<(f64, String)> = (0..n)
            .map(|i| {
                let t: f64 = self.mpv.get_property(&format!("chapter-list/{i}/time")).unwrap_or(0.0);
                let title: String = self
                    .mpv
                    .get_property(&format!("chapter-list/{i}/title"))
                    .unwrap_or_else(|_| format!("Capítulo {}", i + 1));
                (t, title)
            })
            .collect();
        *self.chapters_cache.borrow_mut() = Some((path, n, list.clone()));
        list
    }

    pub fn current_chapter(&self) -> i64 {
        self.mpv.get_property("chapter").unwrap_or(-1)
    }

    pub fn go_chapter(&self, index: i64) {
        let chapters = self.chapters();
        if let Some((t, title)) = chapters.get(index.max(0) as usize) {
            self.cmd("seek", &[&t.to_string(), "absolute", "exact"]);
            self.osd(&format!("Capítulo: {title}"));
        }
    }

    pub fn chapter_step(&self, delta: i64) {
        if self.chapters().is_empty() {
            self.osd("Este video no tiene capítulos");
            return;
        }
        self.go_chapter(self.current_chapter() + delta);
    }

    // ---------- Vista previa al pasar el mouse por la barra ----------

    pub fn set_osd_geometry(&self, aspect: f64, fullscreen: bool, bottom_margin: f64) {
        if aspect.is_finite() && aspect > 0.0 {
            self.osd_aspect.set(aspect);
        }
        self.osd_fullscreen.set(fullscreen);
        self.osd_margin.set(bottom_margin);
        self.osd_px.set((0, 0));
    }

    /// Muestra la miniatura y el tiempo del punto `frac` (0..1) de la barra;
    /// `None` los oculta.
    pub fn hover_preview(&self, frac: Option<f64>) {
        let (path, duration) = self.media_cache.borrow().clone();
        let frac = frac.filter(|_| path.is_some() && duration > 0.0);
        if frac == self.hover.get() && frac.is_some() {
            return;
        }
        self.hover.set(frac);
        let Some(f) = frac else {
            self.cmd("overlay-remove", &["1"]);
            self.cmd("osd-overlay", &["1", "none", ""]);
            self.last_thumb_x.set(i64::MIN);
            return;
        };
        let t = f * duration;
        // Miniatura solo para archivos locales
        if path.as_deref().is_some_and(|p| !is_url(p)) {
            self.ensure_thumbnailer();
            if let (Some(th), Some(path)) = (self.thumbs.borrow().as_ref(), path.as_deref()) {
                th.load(path);
                th.request(t);
            }
        }
        self.draw_preview(f, t, true);
    }

    /// Se llama periódicamente: muestra la miniatura en cuanto el segundo mpv la termina.
    pub fn preview_tick(&self) {
        if let Some(f) = self.hover.get() {
            let duration = self.media_cache.borrow().1;
            if duration > 0.0 {
                self.draw_preview(f, f * duration, false);
            }
        }
    }

    fn draw_preview(&self, f: f64, t: f64, moved: bool) {
        let (mut ow, mut oh) = self.osd_px.get();
        if ow <= 0 || oh <= 0 {
            ow = self.mpv.get_property("osd-width").unwrap_or(0);
            oh = self.mpv.get_property("osd-height").unwrap_or(0);
            self.osd_px.set((ow, oh));
        }
        if ow <= 0 || oh <= 0 {
            return;
        }
        let margin = self.osd_margin.get() as i64;
        let mut text_bottom = (oh - margin) as f64; // borde inferior del texto, en píxeles
        let mut half_width = 60.0; // mitad del ancho que ocupa lo mostrado, para no salirse del video

        let thumbs = self.thumbs.borrow();
        if let Some(th) = thumbs.as_ref().filter(|th| th.ready()) {
            let (tw, tht) = (th.w, th.h);
            let x = ((f * ow as f64) as i64 - tw / 2).clamp(4, (ow - tw - 4).max(4));
            let y = (oh - margin - tht).max(0);
            let new_frame = th.has_new_frame();
            if new_frame || (moved && x != self.last_thumb_x.get()) {
                self.cmd(
                    "overlay-add",
                    &[
                        "1",
                        &x.to_string(),
                        &y.to_string(),
                        &th.file().to_string_lossy(),
                        "0",
                        "bgra",
                        &tw.to_string(),
                        &tht.to_string(),
                        &(tw * 4).to_string(),
                    ],
                );
                self.last_thumb_x.set(x);
                if new_frame {
                    th.mark_shown();
                }
            }
            text_bottom = (y - 4) as f64;
            half_width = tw as f64 / 2.0 + 4.0;
        }

        // Tiempo, centrado sobre la miniatura (o sobre la barra si no hay miniatura)
        let k = 720.0 / oh as f64; // pasamos de píxeles a las coordenadas del texto (alto 720)
        let x_px = (f * ow as f64).clamp(half_width, (ow as f64 - half_width).max(half_width));
        let text = format!(
            "{{\\an2\\pos({:.0},{:.0})\\fs30\\bord2\\shad0\\1c&HFFFFFF&\\3c&H202020&}}{}",
            x_px * k,
            text_bottom * k,
            fmt_time(t)
        );
        self.cmd("osd-overlay", &["1", "ass-events", &text, "0", "720"]);
    }
}

/// Carpeta de capturas: Imágenes\Foxy Player
fn screenshot_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("USERPROFILE").map(|h| std::path::PathBuf::from(h).join("Pictures").join("Foxy Player"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_reaplica_preferencias_cambiadas() {
        let prev = vec![("hwdec", "auto-safe".into()), ("sub-scale", "1".into())];
        let same = vec![("hwdec", "auto-safe".into()), ("sub-scale", "1".into())];
        assert!(changed_settings(&prev, &same).is_empty());
        let next = vec![("hwdec", "auto-safe".into()), ("sub-scale", "1.25".into())];
        let changed = changed_settings(&prev, &next);
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].0, "sub-scale");
        assert_eq!(changed[0].1, "1.25");
    }
}
