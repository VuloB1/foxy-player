//! Ventana principal: barra de menú, video, controles, lista de reproducción
//! y barra de estado.

use crate::{
    config::Config,
    controls::{self, ControlState, Host, Rect, cmd, color, probe},
    files,
    integration::{self, Integration, MediaState},
    menu::{self, Item},
    overlay::{OVERLAY_H, Overlay},
    player::{Player, Status, TrackKind},
    prefs::{self, Pref, Preferences},
    tools::{self, ToolEvent},
    update::{self, UpdateEvent},
    trace,
    video_host::VideoHost,
    win,
};
use gpui::{
    Bounds, Context, Div, ExternalPaths, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, ScrollDelta, ScrollEvent, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, canvas, div,
    img, point, prelude::*, px, rgb, size, uniform_list, Image, ImageFormat,
};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

const MENU_H: f32 = 26.0;
const STATUS_H: f32 = 24.0;
const PLAYLIST_W: f32 = 280.0;
/// Desplazamiento de un touchpad que cuenta como un clic de rueda
const PIXELS_PER_NOTCH: f32 = 60.0;
/// Pausa entre giros de rueda que cuenta como un "nuevo" giro (para pasar de 100 %)
const NEW_GESTURE: Duration = Duration::from_millis(450);
const CURSOR_HIDE: Duration = Duration::from_secs(2);

/// Niveles rápidos de nitidez del menú (desactivada, suave, media, fuerte, máxima)
const SHARP_PRESETS: [u8; 5] = [0, 25, 50, 75, 100];

const MENU_TITLES: [&str; 6] = ["Archivo", "Ver", "Reproducir", "Imagen", "Navegar", "Ayuda"];

fn idle_logo() -> Arc<Image> {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    LOGO.get_or_init(|| {
        Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../assets/idle.png").to_vec()))
    })
    .clone()
}
const ASPECTS: [(&str, &str); 5] =
    [("Automática", "no"), ("16:9", "16:9"), ("4:3", "4:3"), ("21:9", "21:9"), ("2.35:1", "2.35:1")];

/// La ventana de controles de pantalla completa se crea al mostrarse y se
/// cierra al ocultarse, así GPUI siempre la dibuja correctamente.
enum OverlayState {
    Hidden,
    Opening,
    Shown(WindowHandle<Overlay>),
}

pub struct PlayerView {
    player: Rc<Player>,
    host: Rc<VideoHost>,
    hwnd: isize,
    focus: FocusHandle,
    title: String,
    controls: ControlState,
    menu_rects: Vec<Rect>,
    config: Config,
    /// Se crea unos instantes después de abrir (activar WinRT y la barra de tareas tarda)
    integration: Option<Integration>,
    ticks: u32,
    // Rueda del mouse
    scroll_acc: f32,
    last_scroll: Instant,
    volume_capped: bool,
    // Pantalla completa y mini reproductor
    fullscreen: bool,
    main_handle: Option<WindowHandle<PlayerView>>,
    overlay: OverlayState,
    want_overlay: bool,
    last_mouse_move: Instant,
    mini: Option<win::SavedPlacement>,
    // Otras ventanas y paneles
    prefs_window: Option<WindowHandle<Preferences>>,
    playlist: Vec<PathBuf>,
    playlist_dir: Option<PathBuf>,
    // Fin de archivo ya procesado (para no saltar dos veces)
    eof_handled: Option<String>,
    // Enlace que se está abriendo (para avisar si falla)
    pending_url: Option<Instant>,
    // Enlace que espera a que termine la descarga de yt-dlp / Deno
    waiting_for_tools: Option<String>,
    // (versión, url, sha256) de la actualización disponible, si la hay
    update_available: Option<(String, String, String)>,
    /// Último estado ya dibujado; si no cambió, el reloj no pide otro frame
    last_ui: Option<Status>,
    last_playlist_len: usize,
    /// Clic simple: se pausa recién cuando vence el doble clic
    click_seq: u32,
    /// Volumen/silencio pendientes de guardar
    audio_dirty_at: Option<Instant>,
}

impl Host for PlayerView {
    fn state(&mut self) -> &mut ControlState {
        &mut self.controls
    }
    fn command(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.run(id, window, cx);
    }
}

impl PlayerView {
    pub fn new(
        player: Rc<Player>,
        host: VideoHost,
        hwnd: isize,
        initial_file: Option<PathBuf>,
        config: Config,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);

        // Reloj de la interfaz: 10 veces por segundo
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let alive = this.update_in(cx, |this, window, cx| {
                    if this.tick(window, cx) {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        // Al cerrar: guardar posición y configuración
        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let bounds = window.window_bounds();
            weak.update(cx, |this, _| this.shutdown(bounds)).ok();
            true
        });

        if config.on_top {
            win::set_topmost(hwnd, true);
        }
        player.set_thumbnails(config.thumb_size);
        trace::mark("PlayerView: preferencias aplicadas");

        let mut view = Self {
            controls: ControlState::new(player.clone()),
            player,
            host: Rc::new(host),
            hwnd,
            focus,
            title: String::new(),
            menu_rects: (0..MENU_TITLES.len()).map(|_| Rect::default()).collect(),
            config,
            integration: None,
            ticks: 0,
            scroll_acc: 0.0,
            last_scroll: Instant::now(),
            volume_capped: false,
            fullscreen: false,
            main_handle: window.window_handle().downcast::<PlayerView>(),
            overlay: OverlayState::Hidden,
            want_overlay: false,
            last_mouse_move: Instant::now(),
            mini: None,
            prefs_window: None,
            playlist: Vec::new(),
            playlist_dir: None,
            eof_handled: None,
            pending_url: None,
            waiting_for_tools: None,
            update_available: None,
            last_ui: None,
            last_playlist_len: 0,
            click_seq: 0,
            audio_dirty_at: None,
        };
        update::check_in_background(false);
        if let Some(file) = initial_file {
            view.open_file(&file);
        }
        view
    }

    /// Guarda todo y sale al instante: la ventana desaparece primero y el proceso
    /// termina sin esperar a que mpv, el segundo mpv de las miniaturas y la GPU
    /// liberen sus recursos uno por uno (eso es lo que hacía lenta la salida).
    fn shutdown(&mut self, bounds: WindowBounds) {
        win::hide_window(self.hwnd);
        win::set_cursor_visible(true);
        self.remember_window(bounds);
        self.player.save_position();
        let st = self.player.status();
        self.config.volume = st.volume;
        self.config.muted = st.muted;
        self.audio_dirty_at = None;
        self.config.save();
        self.player.cleanup();
        trace::mark("Saliendo");
        std::process::exit(0);
    }

    fn open_file(&mut self, path: &Path) {
        let name = path.to_string_lossy();
        if files::is_url(&name) {
            self.open_media_url(&name);
            return;
        }
        self.player.open(path);
        self.eof_handled = None;
        self.config.add_recent(&name);
        self.config.save();
    }

    /// Abre un enlace; si faltan yt-dlp o Deno, los descarga y lo abre después.
    fn open_media_url(&mut self, url: &str) {
        let missing = !self.player.ytdlp_present() || (tools::is_youtube(url) && !tools::deno_ready());
        if missing {
            self.waiting_for_tools = Some(url.to_string());
            self.player.osd("Descargando yt-dlp y Deno (solo la primera vez, unos 60 MB)...");
            tools::download_in_background();
            return;
        }
        self.start_url(url);
    }

    /// Recuerda posición y tamaño de la ventana (no el del mini reproductor ni el de pantalla completa).
    /// Devuelve true si algo cambió.
    fn remember_window(&mut self, wb: WindowBounds) -> bool {
        if self.mini.is_some() {
            return false;
        }
        let (b, maximized) = match wb {
            WindowBounds::Windowed(b) => (b, false),
            WindowBounds::Maximized(b) => (b, true),
            // En pantalla completa, los límites guardados son los de la ventana normal
            WindowBounds::Fullscreen(b) => (b, self.config.window_maximized),
        };
        let now = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
        let changed = self.config.window != Some(now) || self.config.window_maximized != maximized;
        self.config.window = Some(now);
        self.config.window_maximized = maximized;
        changed
    }

    /// Se llama 10 veces por segundo. Devuelve true si hay que redibujar la ventana.
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Cada ~2 s se guarda dónde está la ventana (así no se pierde si el programa se cierra mal)
        if self.ticks % 20 == 5 && self.remember_window(window.window_bounds()) {
            self.config.save();
        }
        // Videos abiertos desde otra instancia (doble clic en el Explorador, "Abrir con"…)
        for file in win::take_incoming() {
            if !file.is_empty() {
                self.open_file(Path::new(&file));
            }
            win::bring_to_front(self.hwnd);
        }
        // Teclas multimedia, panel de Windows y botones de la barra de tareas
        for id in integration::take_commands() {
            self.run(id, window, cx);
        }

        let st = self.player.status();
        self.player.preview_tick();

        // Descarga / actualización de yt-dlp y Deno
        for event in tools::take_events() {
            match event {
                ToolEvent::Ready => {
                    self.player.osd("Listo: componentes para enlaces instalados");
                    if let Some(url) = self.waiting_for_tools.take() {
                        self.start_url(&url);
                    }
                }
                ToolEvent::Info(m) => self.player.osd(&m),
                ToolEvent::Failed(m) => {
                    self.waiting_for_tools = None;
                    self.player.osd(&format!("Error: {m}"));
                }
            }
        }

        // Actualizaciones de Foxy Player desde GitHub
        for event in update::take_events() {
            match event {
                UpdateEvent::Available { version, url, digest } => {
                    let msg = format!("Foxy Player {version} disponible: Ayuda > Instalar actualizaci\u{00f3}n");
                    self.update_available = Some((version, url, digest));
                    self.player.osd(&msg);
                }
                UpdateEvent::UpToDate(manual) => {
                    if manual {
                        self.player.osd("Foxy Player ya est\u{00e1} en su \u{00fa}ltima versi\u{00f3}n");
                    }
                }
                UpdateEvent::Ready(path) => {
                    let _ = std::process::Command::new(&path).spawn();
                    self.shutdown(window.window_bounds());
                }
                UpdateEvent::Failed(m, avisar) => {
                    if avisar {
                        self.player.osd(&format!("Error: {m}"));
                    }
                }
            }
        }

        // Aviso si un enlace no se pudo abrir
        if let Some(t0) = self.pending_url {
            if st.duration > 0.0 || st.pos > 0.0 || t0.elapsed() > Duration::from_secs(90) {
                self.pending_url = None;
            } else if t0.elapsed() > Duration::from_millis(2500) && self.player.idle() {
                self.pending_url = None;
                self.player.osd("No se pudo abrir el enlace (detalles en %APPDATA%/Foxy Player/mpv.log)");
            }
        }

        // El volumen se anota al toque y se guarda medio segundo después del último cambio
        if (st.volume - self.config.volume).abs() > 0.5 || st.muted != self.config.muted {
            self.config.volume = st.volume;
            self.config.muted = st.muted;
            self.audio_dirty_at = Some(Instant::now());
        }
        if self.audio_dirty_at.is_some_and(|t| t.elapsed() >= Duration::from_millis(500)) {
            self.audio_dirty_at = None;
            self.config.save();
        }

        // Al terminar un archivo, seguir con el siguiente de la carpeta
        let eof = self.player.eof();
        if !eof {
            self.eof_handled = None;
        }
        if self.config.auto_next && eof && st.path.is_some() && self.eof_handled != st.path {
            self.eof_handled = st.path.clone();
            if let Some(next) = st.path.as_deref().and_then(|p| files::sibling(Path::new(p), true)) {
                self.open_file(&next);
            }
        }

        // Ocultar el cursor en pantalla completa si el mouse está quieto
        if self.fullscreen && !self.want_overlay && self.last_mouse_move.elapsed() > CURSOR_HIDE {
            win::set_cursor_visible(false);
        }

        // Estado para Windows (panel multimedia y barra de tareas)
        let title = if st.media_title.is_empty() { st.filename.clone().unwrap_or_default() } else { st.media_title.clone() };
        self.ticks = self.ticks.saturating_add(1);
        if self.integration.is_none() && self.ticks >= 10 {
            self.integration = Some(Integration::new(self.hwnd));
            trace::mark("Integración con Windows lista");
        }
        if let Some(integration) = &mut self.integration {
            integration.update(&MediaState {
                loaded: st.loaded(),
                playing: st.loaded() && !st.paused,
                title: &title,
                pos: st.pos,
                duration: st.duration,
            });
        }

        self.refresh_playlist(&st);

        let playlist_changed = self.playlist.len() != self.last_playlist_len;
        self.last_playlist_len = self.playlist.len();
        let ui_changed = self.last_ui.as_ref().is_none_or(|prev| st.ui_differs(prev));
        self.last_ui = Some(st);
        ui_changed || playlist_changed
    }

    fn refresh_playlist(&mut self, st: &Status) {
        if !self.config.show_playlist {
            return;
        }
        let dir = st
            .path
            .as_deref()
            .filter(|p| !files::is_url(p))
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
        if dir != self.playlist_dir {
            self.playlist = dir.as_deref().map(files::folder_list).unwrap_or_default();
            self.playlist_dir = dir;
        }
    }

    // ---------- Comandos ----------

    pub fn run(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.player.clone();
        match id {
            cmd::OPEN => self.file_dialog(false, window, cx),
            cmd::SUB_LOAD => self.file_dialog(true, window, cx),
            cmd::OPEN_URL => self.open_clipboard_url(cx),
            cmd::CLOSE => p.close(),
            cmd::EXIT => self.shutdown(window.window_bounds()),
            cmd::SCREENSHOT => p.screenshot(),
            cmd::FULLSCREEN => {
                if self.mini.is_some() {
                    self.toggle_mini(window);
                }
                window.toggle_fullscreen();
            }
            cmd::MINI => self.toggle_mini(window),
            cmd::PLAYLIST => {
                self.config.show_playlist = !self.config.show_playlist;
                self.playlist_dir = None;
                self.config.save();
            }
            cmd::STATUSBAR => {
                self.config.show_status = !self.config.show_status;
                self.config.save();
            }
            cmd::PREFERENCES => self.open_preferences(cx),
            cmd::ON_TOP => self.set_pref(Pref::OnTop, (!self.config.on_top) as usize, window, cx),
            cmd::AUTO_NEXT => self.set_pref(Pref::AutoNext, (!self.config.auto_next) as usize, window, cx),
            cmd::SMOOTH => self.set_pref(Pref::Smooth, (!self.config.smooth) as usize, window, cx),
            cmd::NORMALIZE => self.set_pref(Pref::Normalize, (!self.config.normalize) as usize, window, cx),
            id if (cmd::THUMB_BASE..cmd::THUMB_BASE + 4).contains(&id) => {
                self.set_pref(Pref::Thumbs, (id - cmd::THUMB_BASE) as usize, window, cx)
            }
            id if (cmd::SHARP_BASE..cmd::SHARP_BASE + 5).contains(&id) => {
                self.set_sharpen(SHARP_PRESETS[(id - cmd::SHARP_BASE) as usize], true, true, cx)
            }
            cmd::SHARP_UP => self.set_sharpen((self.config.sharpen + 10).min(100), true, true, cx),
            cmd::SHARP_DOWN => self.set_sharpen(self.config.sharpen.saturating_sub(10), true, true, cx),
            cmd::A4K_OFF => self.set_pref(Pref::Anime4k, 0, window, cx),
            cmd::A4K_FAST => self.set_pref(Pref::Anime4k, 1, window, cx),
            cmd::A4K_HQ => self.set_pref(Pref::Anime4k, 2, window, cx),
            cmd::PLAY_PAUSE => p.toggle_pause(),
            cmd::PLAY => p.play(),
            cmd::PAUSE => p.pause(),
            cmd::STOP => p.stop(),
            cmd::FRAME_STEP => p.frame_step(true),
            cmd::FRAME_BACK => p.frame_step(false),
            cmd::FASTER => p.change_speed(0.25),
            cmd::SLOWER => p.change_speed(-0.25),
            cmd::NORMAL_SPEED => p.reset_speed(),
            cmd::AB_LOOP => p.ab_loop(),
            cmd::SUB_DELAY_MINUS => p.sub_delay(-0.1),
            cmd::SUB_DELAY_PLUS => p.sub_delay(0.1),
            cmd::AUDIO_DELAY_MINUS => p.audio_delay(-0.1),
            cmd::AUDIO_DELAY_PLUS => p.audio_delay(0.1),
            cmd::DELAYS_RESET => p.reset_delays(),
            cmd::SUB_BIGGER | cmd::SUB_SMALLER => {
                self.config.sub_scale = p.sub_scale(if id == cmd::SUB_BIGGER { 0.1 } else { -0.1 });
                self.config.save();
            }
            cmd::BRIGHT_UP => p.adjust_image("brightness", "Brillo", 5),
            cmd::BRIGHT_DOWN => p.adjust_image("brightness", "Brillo", -5),
            cmd::CONTRAST_UP => p.adjust_image("contrast", "Contraste", 5),
            cmd::CONTRAST_DOWN => p.adjust_image("contrast", "Contraste", -5),
            cmd::SAT_UP => p.adjust_image("saturation", "Saturación", 5),
            cmd::SAT_DOWN => p.adjust_image("saturation", "Saturación", -5),
            cmd::ZOOM_IN => p.zoom(0.1),
            cmd::ZOOM_OUT => p.zoom(-0.1),
            cmd::ROTATE => p.rotate(),
            cmd::FILL => p.toggle_fill(),
            cmd::IMAGE_RESET => p.reset_image(),
            cmd::PREV => self.step_file(false),
            cmd::NEXT => self.step_file(true),
            cmd::JUMP_FWD => p.seek_by(5.0),
            cmd::JUMP_BACK => p.seek_by(-5.0),
            cmd::JUMP_FWD_BIG => p.seek_by(30.0),
            cmd::JUMP_BACK_BIG => p.seek_by(-30.0),
            cmd::CHAPTER_NEXT => p.chapter_step(1),
            cmd::CHAPTER_PREV => p.chapter_step(-1),
            cmd::VOL_UP => p.add_volume(5.0),
            cmd::VOL_DOWN => p.add_volume(-5.0),
            cmd::MUTE => p.toggle_mute(),
            cmd::GO_LIVE => p.go_live(),
            cmd::RELOAD_STREAM => p.reload_stream(),
            cmd::UPDATE_YTDLP => {
                p.osd("Actualizando yt-dlp...");
                tools::update_in_background();
            }
            cmd::CHECK_UPDATE => {
                if let Some((v, url, digest)) = self.update_available.clone() {
                    p.osd(&format!("Descargando Foxy Player {v}..."));
                    update::install_in_background(&v, &url, &digest);
                } else {
                    p.osd("Buscando actualizaciones...");
                    update::check_in_background(true);
                }
            }
            cmd::ABOUT => p.osd(&format!("Foxy Player {} · Rust + GPUI + mpv", env!("CARGO_PKG_VERSION"))),
            cmd::CLEAR_RECENT => {
                self.config.recent.clear();
                self.config.save();
            }
            id if (cmd::ASPECT_BASE..cmd::ASPECT_BASE + ASPECTS.len() as u32).contains(&id) => {
                p.set_aspect(ASPECTS[(id - cmd::ASPECT_BASE) as usize].1)
            }
            id if (cmd::RECENT_BASE..cmd::RECENT_BASE + 10).contains(&id) => {
                if let Some(path) = self.config.recent.get((id - cmd::RECENT_BASE) as usize).cloned() {
                    self.open_file(Path::new(&path));
                }
            }
            cmd::SUB_OFF => p.set_track(TrackKind::Sub, None),
            id if id >= cmd::CHAPTER_BASE => p.go_chapter((id - cmd::CHAPTER_BASE) as i64),
            id if id > cmd::SUB_BASE => p.set_track(TrackKind::Sub, Some((id - cmd::SUB_BASE) as i64)),
            id if id > cmd::AUDIO_BASE => p.set_track(TrackKind::Audio, Some((id - cmd::AUDIO_BASE) as i64)),
            _ => {}
        }
        cx.notify();
    }

    // ---------- Preferencias ----------

    /// Opción elegida actualmente para cada preferencia (índice en la ventana de preferencias).
    pub fn pref_index(&self, pref: Pref) -> usize {
        let c = &self.config;
        match pref {
            Pref::AudioLang => prefs::LANGS.iter().position(|(_, v)| *v == c.audio_lang).unwrap_or(0),
            Pref::SubLang => prefs::LANGS.iter().position(|(_, v)| *v == c.sub_lang).unwrap_or(0),
            Pref::SubSize => prefs::SUB_SIZES.iter().position(|(_, v)| (v - c.sub_scale).abs() < 0.01).unwrap_or(1),
            Pref::Smooth => c.smooth as usize,
            Pref::Anime4k => c.anime4k as usize,
            Pref::Hwdec => c.hwdec as usize,
            Pref::Thumbs => c.thumb_size as usize,
            Pref::Normalize => c.normalize as usize,
            Pref::AutoNext => c.auto_next as usize,
            Pref::LiveLatency => c.live_low_latency as usize,
            Pref::OnTop => c.on_top as usize,
        }
    }

    pub fn set_pref(&mut self, pref: Pref, index: usize, _window: &mut Window, cx: &mut Context<Self>) {
        let on = index == 1;
        let c = &mut self.config;
        let message = match pref {
            Pref::AudioLang => {
                c.audio_lang = prefs::LANGS.get(index).map_or("", |l| l.1).to_string();
                None
            }
            Pref::SubLang => {
                c.sub_lang = prefs::LANGS.get(index).map_or("", |l| l.1).to_string();
                None
            }
            Pref::SubSize => {
                c.sub_scale = prefs::SUB_SIZES.get(index).map_or(1.0, |s| s.1);
                None
            }
            Pref::Smooth => {
                c.smooth = on;
                Some(if on { "Movimiento fluido: activado" } else { "Movimiento fluido: desactivado" })
            }
            Pref::Anime4k => {
                c.anime4k = index.min(2) as u8;
                None
            }
            Pref::Hwdec => {
                c.hwdec = on;
                None
            }
            Pref::Thumbs => {
                c.thumb_size = index.min(3) as u8;
                None
            }
            Pref::Normalize => {
                c.normalize = on;
                Some(if on { "Normalizar volumen: activado" } else { "Normalizar volumen: desactivado" })
            }
            Pref::AutoNext => {
                c.auto_next = on;
                None
            }
            Pref::LiveLatency => {
                c.live_low_latency = on;
                None
            }
            Pref::OnTop => {
                c.on_top = on;
                if self.mini.is_none() {
                    win::set_topmost(self.hwnd, on);
                }
                Some(if on { "Siempre visible: activado" } else { "Siempre visible: desactivado" })
            }
        };
        self.config.save();
        self.player.apply_settings(&self.config);
        if pref == Pref::Anime4k {
            self.player.announce_anime4k(&self.config);
        }
        if let Some(m) = message {
            self.player.osd(m);
        }
        cx.notify();
    }

    /// Nivel de nitidez actual (0 = desactivada).
    pub fn sharpen(&self) -> u8 {
        self.config.sharpen
    }

    /// Cambia la nitidez estilo FSR. `persist`: guardar en disco (no hace falta en cada paso de un arrastre).
    pub fn set_sharpen(&mut self, percent: u8, persist: bool, announce: bool, cx: &mut Context<Self>) {
        let percent = percent.min(100);
        if percent == self.config.sharpen && !persist {
            return;
        }
        self.config.sharpen = percent;
        self.player.apply_settings(&self.config);
        if persist {
            self.config.save();
        }
        if announce {
            self.player.announce_sharpen(percent);
        }
        cx.notify();
    }

    fn open_preferences(&mut self, cx: &mut Context<Self>) {
        // Si ya está abierta, solo traerla al frente
        if let Some(h) = self.prefs_window {
            if h.update(cx, |_, window, _| window.activate_window()).is_ok() {
                return;
            }
        }
        let Some(main) = self.main_handle else { return };
        let bounds = Bounds::centered(None, size(px(620.), px(640.)), cx);
        cx.spawn(async move |this, cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some("Preferencias — Foxy Player".into()), ..Default::default() }),
                ..Default::default()
            };
            let task = cx.update(|cx| cx.open_window(options, move |_, cx| cx.new(|_| Preferences::new(main))));
            if let Ok(handle) = task.await {
                this.update(cx, |this, _| this.prefs_window = Some(handle)).ok();
            }
        })
        .detach();
    }

    // ---------- Archivos ----------

    /// Diálogo para abrir un video (o un subtítulo si `subtitle` es true).
    fn file_dialog(&mut self, subtitle: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Fuera del evento actual: el diálogo tiene su propio bucle de mensajes
        cx.spawn_in(window, async move |this, cx| {
            let dialog = if subtitle {
                rfd::FileDialog::new().set_title("Cargar subtítulo").add_filter("Subtítulos", files::SUB_EXTS)
            } else {
                rfd::FileDialog::new().set_title("Abrir archivo").add_filter("Video y audio", files::MEDIA_EXTS)
            };
            if let Some(p) = dialog.pick_file() {
                this.update_in(cx, |this, _, cx| {
                    if subtitle {
                        this.player.add_subtitle(&p);
                    } else {
                        this.open_file(&p);
                    }
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// Abre el enlace copiado en el portapapeles (YouTube y otros sitios, vía yt-dlp).
    fn open_clipboard_url(&mut self, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
        let url = text.trim();
        if files::is_url(url) {
            self.open_media_url(url);
        } else {
            self.player.osd("Copia primero un enlace (http o https) y vuelve a intentarlo");
        }
    }

    fn start_url(&mut self, url: &str) {
        self.pending_url = Some(Instant::now());
        self.player.open_url(url);
        self.eof_handled = None;
        self.config.add_recent(url);
        self.config.save();
    }

    fn step_file(&mut self, forward: bool) {
        let Some(cur) = self.player.status().path else { return };
        match files::sibling(Path::new(&cur), forward) {
            Some(p) => self.open_file(&p),
            None => self.player.osd(if forward { "Último archivo de la carpeta" } else { "Primer archivo de la carpeta" }),
        }
    }

    // ---------- Mini reproductor ----------

    fn toggle_mini(&mut self, window: &mut Window) {
        if let Some(saved) = self.mini.take() {
            win::leave_mini(self.hwnd, saved, self.config.on_top);
        } else if window.is_fullscreen() {
            self.player.osd("Sal de pantalla completa para usar el mini reproductor");
        } else {
            self.mini = win::enter_mini(self.hwnd, window.scale_factor());
            if self.mini.is_some() {
                self.player.osd("Mini reproductor (doble clic o Esc para volver)");
            }
        }
    }

    // ---------- Menús ----------

    fn track_items(&self, kind: TrackKind, base: u32) -> Vec<Item> {
        self.player
            .tracks(kind)
            .into_iter()
            .map(|t| Item::cmd(base + t.id as u32, t.label).checked(t.selected))
            .collect()
    }

    fn speed_menu(&self) -> Item {
        Item::sub(
            "Velocidad",
            vec![
                Item::cmd(cmd::FASTER, "Aumentar\tCtrl+↑"),
                Item::cmd(cmd::SLOWER, "Disminuir\tCtrl+↓"),
                Item::cmd(cmd::NORMAL_SPEED, "Normal\tCtrl+R"),
            ],
        )
    }

    fn audio_menu(&self) -> Item {
        let mut items = self.track_items(TrackKind::Audio, cmd::AUDIO_BASE);
        if !items.is_empty() {
            items.push(Item::Sep);
        }
        items.extend([
            Item::cmd(cmd::AUDIO_DELAY_MINUS, "Retrasar audio −100 ms\tShift+F1"),
            Item::cmd(cmd::AUDIO_DELAY_PLUS, "Adelantar audio +100 ms\tShift+F2"),
            Item::Sep,
            Item::cmd(cmd::NORMALIZE, "Normalizar volumen").checked(self.config.normalize),
        ]);
        Item::sub("Audio", items)
    }

    fn subtitle_menu(&self) -> Item {
        let tracks = self.track_items(TrackKind::Sub, cmd::SUB_BASE);
        let none_selected = !tracks.iter().any(|t| matches!(t, Item::Cmd { checked: true, .. }));
        let mut items = vec![Item::cmd(cmd::SUB_OFF, "Desactivados").checked(none_selected)];
        if !tracks.is_empty() {
            items.push(Item::Sep);
            items.extend(tracks);
        }
        items.extend([
            Item::Sep,
            Item::cmd(cmd::SUB_LOAD, "Cargar desde archivo..."),
            Item::Sep,
            Item::cmd(cmd::SUB_DELAY_MINUS, "Retraso −100 ms\tF1"),
            Item::cmd(cmd::SUB_DELAY_PLUS, "Retraso +100 ms\tF2"),
            Item::cmd(cmd::DELAYS_RESET, "Restablecer retrasos"),
            Item::Sep,
            Item::cmd(cmd::SUB_BIGGER, "Más grandes\tAlt+↑"),
            Item::cmd(cmd::SUB_SMALLER, "Más pequeños\tAlt+↓"),
        ]);
        Item::sub("Subtítulos", items)
    }

    fn recent_menu(&self) -> Item {
        let mut items: Vec<Item> = self
            .config
            .recent
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let name = Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone());
                Item::cmd(cmd::RECENT_BASE + i as u32, format!("{}. {name}", i + 1))
            })
            .collect();
        if !items.is_empty() {
            items.push(Item::Sep);
            items.push(Item::cmd(cmd::CLEAR_RECENT, "Borrar lista"));
        }
        Item::sub("Archivos recientes", items)
    }

    fn chapter_menu(&self) -> Item {
        let current = self.player.current_chapter();
        let items = self
            .player
            .chapters()
            .into_iter()
            .enumerate()
            .map(|(i, (t, title))| {
                Item::cmd(cmd::CHAPTER_BASE + i as u32, format!("{title}\t{}", files::fmt_time(t)))
                    .checked(i as i64 == current)
            })
            .collect();
        Item::sub("Capítulos", items)
    }

    /// Opciones que solo existen en transmisiones en vivo.
    fn live_items(&self) -> Vec<Item> {
        if !self.player.status().live {
            return Vec::new();
        }
        vec![
            Item::Sep,
            Item::cmd(cmd::GO_LIVE, "Ir al directo (sin reconectar)\tG"),
            Item::cmd(cmd::RELOAD_STREAM, "Recargar transmisión (puede mostrar anuncios)"),
        ]
    }

    fn thumbs_menu(&self) -> Item {
        let m = self.config.thumb_size;
        let names = ["Desactivadas", "Pequeñas", "Medianas", "Grandes"];
        Item::sub(
            "Miniaturas de la barra",
            names.iter().enumerate().map(|(i, n)| Item::cmd(cmd::THUMB_BASE + i as u32, *n).checked(m as usize == i)).collect(),
        )
    }

    fn sharpen_menu(&self) -> Item {
        let names = ["Desactivada", "Suave (25 %)", "Media (50 %)", "Fuerte (75 %)", "Máxima (100 %)"];
        let mut items: Vec<Item> = names
            .iter()
            .enumerate()
            .map(|(i, n)| Item::cmd(cmd::SHARP_BASE + i as u32, *n).checked(self.config.sharpen == SHARP_PRESETS[i]))
            .collect();
        items.push(Item::Sep);
        items.push(Item::cmd(cmd::SHARP_UP, "Más nitidez\tCtrl+Alt+↑"));
        items.push(Item::cmd(cmd::SHARP_DOWN, "Menos nitidez\tCtrl+Alt+↓"));
        Item::sub(format!("Nitidez (FSR): {}", if self.config.sharpen == 0 { "no".to_string() } else { format!("{} %", self.config.sharpen) }), items)
    }

    fn anime4k_menu(&self) -> Item {
        let m = self.config.anime4k;
        Item::sub(
            "Anime4K",
            vec![
                Item::cmd(cmd::A4K_OFF, "Desactivado").checked(m == 0),
                Item::cmd(cmd::A4K_FAST, "Rápido").checked(m == 1),
                Item::cmd(cmd::A4K_HQ, "Calidad").checked(m == 2),
            ],
        )
    }

    fn menu_items(&self, index: usize, fullscreen: bool) -> Vec<Item> {
        let loaded = self.player.status().loaded();
        match index {
            0 => vec![
                Item::cmd(cmd::OPEN, "Abrir archivo...\tCtrl+O"),
                Item::cmd(cmd::OPEN_URL, "Abrir enlace copiado\tCtrl+V"),
                self.recent_menu(),
                Item::cmd(cmd::SUB_LOAD, "Cargar subtítulo...").enabled(loaded),
                Item::Sep,
                Item::cmd(cmd::SCREENSHOT, "Guardar captura\tAlt+I").enabled(loaded),
                Item::Sep,
                Item::cmd(cmd::CLOSE, "Cerrar").enabled(loaded),
                Item::Sep,
                Item::cmd(cmd::EXIT, "Salir\tAlt+X"),
            ],
            1 => vec![
                Item::cmd(cmd::FULLSCREEN, "Pantalla completa\tAlt+Enter").checked(fullscreen),
                Item::cmd(cmd::MINI, "Mini reproductor\tCtrl+M").checked(self.mini.is_some()),
                Item::Sep,
                Item::cmd(cmd::PLAYLIST, "Lista de reproducción\tCtrl+P").checked(self.config.show_playlist),
                Item::cmd(cmd::STATUSBAR, "Barra de estado").checked(self.config.show_status),
                self.thumbs_menu(),
                Item::cmd(cmd::ON_TOP, "Siempre visible\tCtrl+T").checked(self.config.on_top),
                Item::Sep,
                Item::cmd(cmd::PREFERENCES, "Preferencias...\tCtrl+,"),
            ],
            2 => {
                let mut v = vec![
                Item::cmd(cmd::PLAY_PAUSE, "Reproducir / Pausa\tEspacio").enabled(loaded),
                Item::cmd(cmd::STOP, "Detener\t.").enabled(loaded),
                Item::Sep,
                Item::cmd(cmd::FRAME_STEP, "Avanzar un fotograma\tCtrl+→").enabled(loaded),
                Item::cmd(cmd::FRAME_BACK, "Retroceder un fotograma\tCtrl+←").enabled(loaded),
                Item::cmd(cmd::AB_LOOP, "Bucle A-B\tL").enabled(loaded),
                Item::Sep,
                self.speed_menu(),
                Item::Sep,
                self.audio_menu(),
                self.subtitle_menu(),
                Item::Sep,
                Item::cmd(cmd::AUTO_NEXT, "Al terminar, reproducir el siguiente").checked(self.config.auto_next),
                ];
                v.extend(self.live_items());
                v
            }
            3 => vec![
                Item::cmd(cmd::SMOOTH, "Movimiento fluido").checked(self.config.smooth),
                self.anime4k_menu(),
                self.sharpen_menu(),
                Item::Sep,
                Item::cmd(cmd::BRIGHT_UP, "Más brillo"),
                Item::cmd(cmd::BRIGHT_DOWN, "Menos brillo"),
                Item::cmd(cmd::CONTRAST_UP, "Más contraste"),
                Item::cmd(cmd::CONTRAST_DOWN, "Menos contraste"),
                Item::cmd(cmd::SAT_UP, "Más saturación"),
                Item::cmd(cmd::SAT_DOWN, "Menos saturación"),
                Item::Sep,
                Item::cmd(cmd::ZOOM_IN, "Acercar\tCtrl+Num +"),
                Item::cmd(cmd::ZOOM_OUT, "Alejar\tCtrl+Num −"),
                Item::cmd(cmd::ROTATE, "Rotar 90°"),
                Item::sub(
                    "Relación de aspecto",
                    ASPECTS.iter().enumerate().map(|(i, (name, _))| Item::cmd(cmd::ASPECT_BASE + i as u32, *name)).collect(),
                ),
                Item::cmd(cmd::FILL, "Rellenar pantalla (recortar barras negras)").checked(self.player.fill()),
                Item::Sep,
                Item::cmd(cmd::IMAGE_RESET, "Restablecer imagen"),
            ],
            4 => vec![
                Item::cmd(cmd::PREV, "Archivo anterior\tRePág").enabled(loaded),
                Item::cmd(cmd::NEXT, "Archivo siguiente\tAvPág").enabled(loaded),
                Item::Sep,
                Item::cmd(cmd::JUMP_BACK, "Retroceder 5 s\t←").enabled(loaded),
                Item::cmd(cmd::JUMP_FWD, "Adelantar 5 s\t→").enabled(loaded),
                Item::cmd(cmd::JUMP_BACK_BIG, "Retroceder 30 s\tShift+←").enabled(loaded),
                Item::cmd(cmd::JUMP_FWD_BIG, "Adelantar 30 s\tShift+→").enabled(loaded),
                Item::Sep,
                Item::cmd(cmd::CHAPTER_PREV, "Capítulo anterior\tCtrl+RePág").enabled(loaded),
                Item::cmd(cmd::CHAPTER_NEXT, "Capítulo siguiente\tCtrl+AvPág").enabled(loaded),
                self.chapter_menu(),
            ],
            _ => vec![
                Item::cmd(cmd::UPDATE_YTDLP, "Actualizar yt-dlp (enlaces)"),
                Item::cmd(
                    cmd::CHECK_UPDATE,
                    match &self.update_available {
                        Some((v, _, _)) => format!("Instalar Foxy Player {v}..."),
                        None => "Buscar actualizaciones...".to_string(),
                    },
                ),
                Item::Sep,
                Item::cmd(cmd::ABOUT, "Acerca de Foxy Player..."),
            ],
        }
    }

    fn context_items(&self, fullscreen: bool) -> Vec<Item> {
        let loaded = self.player.status().loaded();
        let mut items = vec![
            Item::cmd(cmd::PLAY_PAUSE, "Reproducir / Pausa\tEspacio").enabled(loaded),
            Item::cmd(cmd::STOP, "Detener\t.").enabled(loaded),
            Item::Sep,
            self.audio_menu(),
            self.subtitle_menu(),
            self.speed_menu(),
            self.chapter_menu(),
            Item::cmd(cmd::AB_LOOP, "Bucle A-B\tL").enabled(loaded),
            Item::Sep,
            Item::cmd(cmd::SMOOTH, "Movimiento fluido").checked(self.config.smooth),
            self.anime4k_menu(),
            self.sharpen_menu(),
            Item::Sep,
            Item::cmd(cmd::SCREENSHOT, "Guardar captura\tAlt+I").enabled(loaded),
            Item::cmd(cmd::FULLSCREEN, "Pantalla completa\tAlt+Enter").checked(fullscreen),
            Item::cmd(cmd::MINI, "Mini reproductor\tCtrl+M").checked(self.mini.is_some()),
            Item::cmd(cmd::ON_TOP, "Siempre visible\tCtrl+T").checked(self.config.on_top),
            Item::Sep,
            Item::cmd(cmd::OPEN, "Abrir archivo...\tCtrl+O"),
            Item::cmd(cmd::OPEN_URL, "Abrir enlace copiado\tCtrl+V"),
            self.recent_menu(),
            Item::cmd(cmd::PREFERENCES, "Preferencias...\tCtrl+,"),
        ];
        items.extend(self.live_items());
        items
    }

    /// Abre un menú nativo en `pos` (coordenadas de la ventana, en píxeles lógicos).
    fn show_menu(&mut self, items: Vec<Item>, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let scale = window.scale_factor();
        let x = (f32::from(pos.x) * scale).round() as i32;
        let y = (f32::from(pos.y) * scale).round() as i32;
        let hwnd = self.hwnd;
        win::set_cursor_visible(true);
        // El menú tiene su propio bucle modal, así que se abre fuera del evento actual
        cx.spawn_in(window, async move |this, cx| {
            if let Some(id) = menu::popup(hwnd, &items, x, y) {
                this.update_in(cx, |this, window, cx| this.run(id, window, cx)).ok();
            }
        })
        .detach();
    }

    // ---------- Pantalla completa ----------

    fn show_overlay(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.want_overlay = true;
        if !matches!(self.overlay, OverlayState::Hidden) {
            return;
        }
        let Some(main) = self.main_handle else { return };
        self.overlay = OverlayState::Opening;

        // Franja inferior de la ventana principal (coordenadas de pantalla)
        let b = window.bounds();
        let bounds = Bounds {
            origin: point(b.origin.x, b.origin.y + b.size.height - px(OVERLAY_H)),
            size: size(b.size.width, px(OVERLAY_H)),
        };
        let (main_hwnd, scale) = (self.hwnd, window.scale_factor());
        let player = self.player.clone();

        cx.spawn(async move |this, cx| {
            let options = WindowOptions {
                kind: WindowKind::PopUp,
                show: true,
                focus: false,
                titlebar: None,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Blurred,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            };
            let task = cx.update(|cx| {
                cx.open_window(options, move |_, cx| cx.new(|cx| Overlay::new(main, player, cx)))
            });
            let Ok(handle) = task.await else {
                this.update(cx, |this, _| this.overlay = OverlayState::Hidden).ok();
                return;
            };
            // Que pertenezca a la principal y no robe el foco; ajuste fino en píxeles reales
            let ov = handle.update(cx, |_, window, _| win::window_hwnd(window)).unwrap_or(0);
            win::setup_overlay(main_hwnd, ov);
            win::show_overlay(main_hwnd, ov, OVERLAY_H, scale);

            let keep = this
                .update(cx, |this, _| {
                    if this.want_overlay {
                        this.overlay = OverlayState::Shown(handle);
                        true
                    } else {
                        this.overlay = OverlayState::Hidden;
                        false
                    }
                })
                .unwrap_or(false);
            if !keep {
                handle.update(cx, |_, window, _| window.remove_window()).ok();
            }
        })
        .detach();
    }

    fn hide_overlay(&mut self, cx: &mut Context<Self>) {
        self.want_overlay = false;
        if let OverlayState::Shown(handle) = self.overlay {
            self.overlay = OverlayState::Hidden;
            cx.defer(move |cx| {
                handle.update(cx, |_, window, _| window.remove_window()).ok();
            });
        }
    }

    // ---------- Entrada ----------

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        let id = match ev.keystroke.key.as_str() {
            "space" => cmd::PLAY_PAUSE,
            "." => cmd::STOP,
            "right" if m.control => cmd::FRAME_STEP,
            "left" if m.control => cmd::FRAME_BACK,
            "right" if m.shift => cmd::JUMP_FWD_BIG,
            "left" if m.shift => cmd::JUMP_BACK_BIG,
            "right" => cmd::JUMP_FWD,
            "left" => cmd::JUMP_BACK,
            "up" if m.control && m.alt => cmd::SHARP_UP,
            "down" if m.control && m.alt => cmd::SHARP_DOWN,
            "up" if m.control => cmd::FASTER,
            "down" if m.control => cmd::SLOWER,
            "up" if m.alt => cmd::SUB_BIGGER,
            "down" if m.alt => cmd::SUB_SMALLER,
            "r" if m.control => cmd::NORMAL_SPEED,
            "up" => cmd::VOL_UP,
            "down" => cmd::VOL_DOWN,
            "m" if m.control => cmd::MINI,
            "m" => cmd::MUTE,
            "l" => cmd::AB_LOOP,
            "g" => cmd::GO_LIVE,
            "i" if m.alt => cmd::SCREENSHOT,
            "t" if m.control => cmd::ON_TOP,
            "p" if m.control => cmd::PLAYLIST,
            "v" if m.control => cmd::OPEN_URL,
            "," if m.control => cmd::PREFERENCES,
            "f1" if m.shift => cmd::AUDIO_DELAY_MINUS,
            "f2" if m.shift => cmd::AUDIO_DELAY_PLUS,
            "f1" => cmd::SUB_DELAY_MINUS,
            "f2" => cmd::SUB_DELAY_PLUS,
            "+" if m.control => cmd::ZOOM_IN,
            "-" if m.control => cmd::ZOOM_OUT,
            "pageup" if m.control => cmd::CHAPTER_PREV,
            "pagedown" if m.control => cmd::CHAPTER_NEXT,
            "pageup" => cmd::PREV,
            "pagedown" => cmd::NEXT,
            "o" if m.control => cmd::OPEN,
            "x" if m.alt => cmd::EXIT,
            "enter" if m.alt => cmd::FULLSCREEN,
            "f11" => cmd::FULLSCREEN,
            "escape" if self.mini.is_some() => cmd::MINI,
            "escape" if window.is_fullscreen() => cmd::FULLSCREEN,
            _ => return,
        };
        self.run(id, window, cx);
    }

    fn on_video_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Clic = pausa; doble clic = pantalla completa (o salir del mini reproductor).
        // El primer clic espera el intervalo de Windows: si llega el segundo, no se toca la pausa.
        self.click_seq = self.click_seq.wrapping_add(1);
        if ev.click_count >= 2 {
            if self.mini.is_some() {
                self.toggle_mini(window);
            } else {
                window.toggle_fullscreen();
            }
            cx.notify();
            return;
        }
        let seq = self.click_seq;
        let wait = win::double_click_time();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update_in(cx, |this, _, cx| {
                if this.click_seq == seq {
                    this.player.toggle_pause();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Rueda sobre el video: volumen (o adelantar con Ctrl).
    /// Cada "clic" de la rueda sube o baja 5 % entre 0 y 100 %, y 15 % por
    /// encima de 100 %. El volumen se frena en 100 %: para amplificar hasta
    /// 200 % hay que soltar la rueda y volver a girarla.
    fn on_scroll(&mut self, ev: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        if now.duration_since(self.last_scroll) > NEW_GESTURE {
            self.volume_capped = false;
        }
        self.last_scroll = now;

        // Convertimos el desplazamiento a "clics" de rueda (Windows usa 3 líneas por clic por defecto)
        self.scroll_acc += match ev.delta {
            ScrollDelta::Lines(p) => p.y / win::wheel_scroll_lines(),
            ScrollDelta::Pixels(p) => f32::from(p.y) / PIXELS_PER_NOTCH,
        };
        while self.scroll_acc.abs() >= 0.999 {
            let up = self.scroll_acc > 0.0;
            self.scroll_acc -= 1.0f32.copysign(self.scroll_acc);
            if ev.modifiers.control {
                self.player.seek_by(if up { 5.0 } else { -5.0 });
            } else {
                self.wheel_volume(up);
            }
        }
        cx.notify();
    }

    fn wheel_volume(&mut self, up: bool) {
        let v = self.player.volume();
        if up {
            if v < 99.5 {
                // Por debajo de 100: de 5 en 5, frenando justo en 100
                let target = (v + 5.0).min(100.0);
                self.player.set_volume(target, 200.0);
                if target >= 99.5 {
                    self.volume_capped = true;
                }
            } else if self.volume_capped {
                // Llegó a 100 en este mismo giro: se queda ahí
                self.player.osd("Vol.: 100 %  (gira otra vez para amplificar)");
            } else {
                // Amplificado: de 15 en 15
                self.player.set_volume(v + 15.0, 200.0);
            }
        } else if v > 100.5 {
            // Bajando desde amplificado: de 15 en 15, sin pasar de largo el 100
            self.player.set_volume((v - 15.0).max(100.0), 200.0);
        } else {
            self.player.set_volume(v - 5.0, 200.0);
        }
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.last_mouse_move = Instant::now();
        win::set_cursor_visible(true);
        if self.fullscreen {
            let h = f32::from(window.viewport_size().height);
            let y = f32::from(ev.position.y);
            if y > h - OVERLAY_H - 30.0 {
                self.show_overlay(window, cx);
            } else if y < h - OVERLAY_H - 120.0 {
                self.hide_overlay(cx);
            }
        }
    }

    // ---------- Elementos ----------

    fn menubar(&self, cx: &mut Context<Self>) -> Div {
        let mut bar = div()
            .h(px(MENU_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(px(4.))
            .bg(rgb(color::PANEL))
            .border_b_1()
            .border_color(rgb(color::BORDER));
        for (i, title) in MENU_TITLES.iter().enumerate() {
            let rect = self.menu_rects[i].clone();
            bar = bar.child(
                div()
                    .relative()
                    .h_full()
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(color::HOVER)))
                    .child(*title)
                    .child(probe(rect.clone()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            let b = rect.get();
                            let items = this.menu_items(i, window.is_fullscreen());
                            this.show_menu(items, point(b.origin.x, b.origin.y + b.size.height), window, cx);
                        }),
                    ),
            );
        }
        bar
    }

    fn playlist_panel(&self, st: &Status, cx: &mut Context<Self>) -> Div {
        let current = st.path.as_deref().and_then(|p| Path::new(p).file_name().map(|n| n.to_os_string()));
        let panel = div()
            .w(px(PLAYLIST_W))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(rgb(color::PANEL))
            .border_l_1()
            .border_color(rgb(color::BORDER))
            .child(
                div()
                    .h(px(28.))
                    .flex_shrink_0()
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(rgb(color::BORDER))
                    .text_xs()
                    .text_color(rgb(color::DIM))
                    .child(format!("Lista de reproducción ({})", self.playlist.len())),
            );
        if self.playlist.is_empty() {
            return panel.child(
                div().p(px(12.)).text_xs().text_color(rgb(color::DIM)).child("Abre un video para ver los archivos de su carpeta"),
            );
        }
        panel.child(
            uniform_list(
                "playlist",
                self.playlist.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|i| {
                            let path = &this.playlist[i];
                            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            let short: String = if name.chars().count() > 38 {
                                name.chars().take(36).collect::<String>() + "…"
                            } else {
                                name
                            };
                            let active = current.as_deref() == path.file_name();
                            let target = path.clone();
                            div()
                                .id(i)
                                .px(px(10.))
                                .py(px(5.))
                                .text_xs()
                                .cursor_pointer()
                                .when(active, |d| d.bg(rgb(0x24384d)).text_color(rgb(0xffffff)))
                                .when(!active, |d| d.hover(|s| s.bg(rgb(color::HOVER))))
                                .child(format!("{}. {short}", i + 1))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                        this.open_file(&target);
                                        cx.notify();
                                    }),
                                )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1(),
        )
    }

    fn statusbar(&self, st: &Status) -> Div {
        let time = self.controls.shown_seek(st).1;
        div()
            .h(px(STATUS_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(px(8.))
            .bg(rgb(color::PANEL))
            .border_t_1()
            .border_color(rgb(color::BORDER))
            .text_xs()
            .text_color(rgb(color::DIM))
            .child(st.info.clone())
            .child(div().flex_1())
            .child(time)
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = if self.controls.seeking() {
            self.last_ui.clone().unwrap_or_else(|| self.player.status())
        } else {
            self.player.status()
        };
        self.fullscreen = window.is_fullscreen();
        if !self.fullscreen {
            self.hide_overlay(cx);
            win::set_cursor_visible(true);
        }
        let fullscreen = self.fullscreen;
        // En pantalla completa o en el mini reproductor solo se ve el video
        let chrome = !fullscreen && self.mini.is_none();

        // Archivos locales: nombre del archivo (como MPC-HC); enlaces: título del video
        let title = match &st.path {
            Some(p) if files::is_url(p) && !st.media_title.is_empty() => Some(st.media_title.clone()),
            _ => st.filename.clone(),
        };
        let title = title.map_or("Foxy Player".to_string(), |f| format!("{f} — Foxy Player"));
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }

        // El área de video mide su propio tamaño y coloca ahí la ventana de mpv
        let host = self.host.clone();
        let player = self.player.clone();
        let loaded = st.loaded();
        let video_probe = canvas(
            move |b, window, _| {
                let s = window.scale_factor();
                let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                host.place(
                    (f32::from(b.origin.x) * s).round() as i32,
                    (f32::from(b.origin.y) * s).round() as i32,
                    (w * s).round() as i32,
                    (h * s).round() as i32,
                    loaded,
                );
                // Margen inferior (px) para el texto y la miniatura: en pantalla completa,
                // por encima de la barra flotante de controles
                let margin = if fullscreen { (OVERLAY_H + 10.0) * s } else { 10.0 * s };
                player.set_osd_geometry((w / h.max(1.0)) as f64, fullscreen, margin as f64);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let video = div()
            .relative()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(0x6f747b))
            .child(video_probe)
            .when(!loaded, |d| {
                d.flex_col()
                    .gap(px(16.))
                    .child(img(idle_logo()).w(px(260.)).h(px(260.)))
                    .child("Arrastra un video aquí, presiona Ctrl+O o copia un enlace y presiona Ctrl+V")
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_video_mouse_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    let items = this.context_items(window.is_fullscreen());
                    this.show_menu(items, ev.position, window, cx);
                }),
            )
            .on_scroll(cx.listener(Self::on_scroll));

        let middle = div()
            .flex_1()
            .w_full()
            .flex()
            .flex_row()
            .child(video)
            .when(chrome && self.config.show_playlist, |d| d.child(self.playlist_panel(&st, cx)));

        let show_status = self.config.show_status;
        let root = div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x000000))
            .text_color(rgb(color::TEXT))
            .text_sm()
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                // Subtítulos se agregan al video actual; lo demás se abre
                let mut opened = false;
                for p in paths.paths() {
                    if files::is_subtitle(p) {
                        this.player.add_subtitle(p);
                    } else if !opened {
                        this.open_file(p);
                        opened = true;
                    }
                }
                cx.notify();
            }))
            .when(chrome, |d| d.child(self.menubar(cx)))
            .child(middle)
            .when(chrome, |d| {
                d.child(controls::controls_bar(&self.controls, &st, false, !show_status, rgb(color::PANEL), cx))
            })
            .when(chrome && show_status, |d| d.child(self.statusbar(&st)));
        controls::with_drag(root, cx)
    }
}
