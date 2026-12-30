//! Barra de controles compartida: la usa la ventana principal y también la
//! ventana flotante que aparece en pantalla completa.

use crate::{
    files::fmt_time,
    player::{Player, Status},
};
use gpui::{
    Bounds, Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Rgba, Window, canvas, div, prelude::*, px, relative, rgb, rgba,
};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

pub const SEEK_H: f32 = 22.0;
pub const TOOLBAR_H: f32 = 34.0;

/// Colores (tema oscuro de MPC-HC)
pub mod color {
    pub const PANEL: u32 = 0x202020;
    pub const BORDER: u32 = 0x3a3a3a;
    pub const TEXT: u32 = 0xdedede;
    pub const DIM: u32 = 0xa0a0a0;
    pub const HOVER: u32 = 0x3a3a3a;
    pub const TROUGH: u32 = 0x141414;
    pub const FILL: u32 = 0x24384d;
    pub const ACCENT: u32 = 0x2f8ce5;
    pub const BOOST: u32 = 0xf0a030;
}

/// Fuente de íconos: "Segoe Fluent Icons" en Windows 11 y "Segoe MDL2 Assets"
/// en Windows 10 (ambas usan los mismos códigos).
pub fn icon_font() -> &'static str {
    static FONT: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        if std::path::Path::new(&windir).join("Fonts").join("SegoeIcons.ttf").exists() {
            "Segoe Fluent Icons"
        } else {
            "Segoe MDL2 Assets"
        }
    })
}
pub mod icon {
    pub const PLAY: &str = "\u{E768}";
    pub const PAUSE: &str = "\u{E769}";
    pub const STOP: &str = "\u{E71A}";
    pub const PREV: &str = "\u{E892}";
    pub const NEXT: &str = "\u{E893}";
    pub const SLOWER: &str = "\u{EB9E}";
    pub const FASTER: &str = "\u{EB9D}";
    pub const STEP: &str = "\u{E76C}";
    pub const VOLUME: &str = "\u{E767}";
    pub const MUTE: &str = "\u{E74F}";
    pub const FULLSCREEN: &str = "\u{E740}";
    pub const WINDOWED: &str = "\u{E73F}";
}

/// Comandos compartidos por menús, botones y atajos
pub mod cmd {
    pub const OPEN: u32 = 1;
    pub const CLOSE: u32 = 2;
    pub const EXIT: u32 = 3;
    pub const SUB_LOAD: u32 = 4;
    pub const SCREENSHOT: u32 = 5;
    pub const OPEN_URL: u32 = 6;
    pub const FULLSCREEN: u32 = 10;
    pub const STATUSBAR: u32 = 11;
    pub const ON_TOP: u32 = 12;
    pub const PREFERENCES: u32 = 13;
    pub const MINI: u32 = 14;
    pub const PLAYLIST: u32 = 15;
    pub const PLAY_PAUSE: u32 = 20;
    pub const STOP: u32 = 21;
    pub const FRAME_STEP: u32 = 22;
    pub const FRAME_BACK: u32 = 23;
    pub const FASTER: u32 = 24;
    pub const SLOWER: u32 = 25;
    pub const NORMAL_SPEED: u32 = 26;
    pub const AB_LOOP: u32 = 27;
    pub const AUTO_NEXT: u32 = 28;
    pub const PREV: u32 = 30;
    pub const NEXT: u32 = 31;
    pub const JUMP_FWD: u32 = 32;
    pub const JUMP_BACK: u32 = 33;
    pub const JUMP_FWD_BIG: u32 = 34;
    pub const JUMP_BACK_BIG: u32 = 35;
    pub const ABOUT: u32 = 40;
    pub const UPDATE_YTDLP: u32 = 41;
    pub const CHECK_UPDATE: u32 = 44;
    pub const GO_LIVE: u32 = 42;
    pub const RELOAD_STREAM: u32 = 43;
    pub const VOL_UP: u32 = 50;
    pub const VOL_DOWN: u32 = 51;
    pub const MUTE: u32 = 52;
    pub const PLAY: u32 = 60;
    pub const PAUSE: u32 = 61;
    pub const SUB_DELAY_MINUS: u32 = 62;
    pub const SUB_DELAY_PLUS: u32 = 63;
    pub const AUDIO_DELAY_MINUS: u32 = 64;
    pub const AUDIO_DELAY_PLUS: u32 = 65;
    pub const DELAYS_RESET: u32 = 66;
    pub const SUB_BIGGER: u32 = 67;
    pub const SUB_SMALLER: u32 = 68;
    pub const SMOOTH: u32 = 70;
    pub const NORMALIZE: u32 = 71;
    pub const A4K_OFF: u32 = 72;
    pub const A4K_FAST: u32 = 73;
    pub const A4K_HQ: u32 = 74;
    pub const BRIGHT_UP: u32 = 80;
    pub const BRIGHT_DOWN: u32 = 81;
    pub const CONTRAST_UP: u32 = 82;
    pub const CONTRAST_DOWN: u32 = 83;
    pub const SAT_UP: u32 = 84;
    pub const SAT_DOWN: u32 = 85;
    pub const ZOOM_IN: u32 = 86;
    pub const ZOOM_OUT: u32 = 87;
    pub const ROTATE: u32 = 88;
    pub const FILL: u32 = 89;
    pub const IMAGE_RESET: u32 = 90;
    pub const ASPECT_BASE: u32 = 91; // 91..96
    pub const CHAPTER_NEXT: u32 = 97;
    pub const CHAPTER_PREV: u32 = 98;
    pub const CLEAR_RECENT: u32 = 99;
    pub const THUMB_BASE: u32 = 110; // 110..114: sin miniaturas, pequeñas, medianas, grandes
    pub const SHARP_BASE: u32 = 120; // 120..124: desactivada, suave, media, fuerte, máxima
    pub const SHARP_UP: u32 = 130;
    pub const SHARP_DOWN: u32 = 131;
    pub const RECENT_BASE: u32 = 100; // 100..110
    pub const AUDIO_BASE: u32 = 1000;
    pub const SUB_BASE: u32 = 2000;
    pub const SUB_OFF: u32 = 2999;
    pub const CHAPTER_BASE: u32 = 3000;
}

pub type Rect = Rc<Cell<Bounds<Pixels>>>;

/// Elemento invisible que guarda sus límites en pantalla.
pub fn probe(cell: Rect) -> impl IntoElement {
    canvas(move |b, _, _| cell.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

#[derive(Clone, Copy)]
pub enum Drag {
    Seek,
    Volume,
}

/// Mientras se arrastra la barra, no se busca más seguido que esto.
const SEEK_DRAG_EVERY: Duration = Duration::from_millis(200);

pub struct ControlState {
    pub player: Rc<Player>,
    drag: Option<Drag>,
    seek_rect: Rect,
    volume_rect: Rect,
    last_seek: Option<Instant>,
    pending_seek: Option<f64>,
    /// Posición del mouse mientras se arrastra; la barra la sigue aunque mpv vaya atrás
    drag_frac: Option<f64>,
}

impl ControlState {
    pub fn new(player: Rc<Player>) -> Self {
        Self {
            player,
            drag: None,
            seek_rect: Rect::default(),
            volume_rect: Rect::default(),
            last_seek: None,
            pending_seek: None,
            drag_frac: None,
        }
    }

    fn apply(&mut self, drag: Drag, pos: Point<Pixels>) {
        let b = match drag {
            Drag::Seek => self.seek_rect.get(),
            Drag::Volume => self.volume_rect.get(),
        };
        let width = f32::from(b.size.width);
        if width <= 0.0 {
            return;
        }
        let f = ((f32::from(pos.x) - f32::from(b.origin.x)) / width).clamp(0.0, 1.0) as f64;
        match drag {
            Drag::Seek => {
                self.drag_frac = Some(f);
                self.pending_seek = Some(f);
                if self.last_seek.is_none_or(|t| t.elapsed() >= SEEK_DRAG_EVERY) {
                    self.flush_seek(false);
                }
            }
            // El slider llega solo hasta 100 %; la amplificación es con la rueda sobre el video
            Drag::Volume => self.player.set_volume(f * 100.0, 100.0),
        }
    }

    fn flush_seek(&mut self, exact: bool) {
        if let Some(f) = self.pending_seek.take() {
            self.player.seek_fraction(f, exact);
            self.last_seek = Some(Instant::now());
        }
    }

    fn finish_drag(&mut self) {
        if matches!(self.drag, Some(Drag::Seek)) {
            if let Some(f) = self.drag_frac.or(self.pending_seek) {
                self.player.seek_fraction(f, true);
            }
        }
        self.pending_seek = None;
        self.drag_frac = None;
        self.drag = None;
    }

    pub fn shown_seek(&self, st: &Status) -> (f32, String) {
        shown_seek(self.drag_frac, st)
    }

    pub fn seeking(&self) -> bool {
        matches!(self.drag, Some(Drag::Seek))
    }

    /// Posición relativa (0..1) de `pos` sobre la barra de búsqueda.
    fn seek_fraction_at(&self, pos: Point<Pixels>) -> Option<f64> {
        let b = self.seek_rect.get();
        let width = f32::from(b.size.width);
        (width > 0.0).then(|| ((f32::from(pos.x) - f32::from(b.origin.x)) / width).clamp(0.0, 1.0) as f64)
    }

    fn start(&mut self, drag: Drag, pos: Point<Pixels>) {
        self.drag = Some(drag);
        self.last_seek = None;
        self.pending_seek = None;
        self.drag_frac = None;
        self.apply(drag, pos);
    }
}

fn shown_seek(drag_frac: Option<f64>, st: &Status) -> (f32, String) {
    if let Some(f) = drag_frac.filter(|_| st.duration > 0.0) {
        let f = f.clamp(0.0, 1.0);
        return (f as f32, format!("{} / {}", fmt_time(f * st.duration), fmt_time(st.duration)));
    }
    let frac = if st.duration > 0.0 { (st.pos / st.duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    (frac, st.time_label())
}

/// Lo que necesita una vista para poder mostrar la barra de controles.
pub trait Host: 'static + Sized {
    fn state(&mut self) -> &mut ControlState;
    fn command(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>);
}

fn tool<T: Host>(glyph: &'static str, id: u32, cx: &mut Context<T>) -> Div {
    div()
        .w(px(30.))
        .h(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(color::HOVER)))
        .font_family(icon_font())
        .text_size(px(15.))
        .child(glyph)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this: &mut T, _: &MouseDownEvent, window, cx| this.command(id, window, cx)),
        )
}

fn drag_start<T: Host>(drag: Drag, cx: &mut Context<T>) -> impl Fn(&MouseDownEvent, &mut Window, &mut gpui::App) + 'static {
    cx.listener(move |this: &mut T, ev: &MouseDownEvent, _, cx| {
        this.state().start(drag, ev.position);
        cx.notify();
    })
}

/// Botón "Ir al directo": salta al borde de la transmisión sin reconectar.
/// Se pone naranja y muestra el retraso acumulado cuando estás atrasado.
fn live_button<T: Host>(lag: f64, cx: &mut Context<T>) -> Div {
    let behind = lag >= 2.0;
    let label = if behind { format!("Ir al directo  −{lag:.0} s") } else { "En directo".to_string() };
    div()
        .ml(px(8.))
        .px(px(10.))
        .h(px(22.))
        .flex()
        .items_center()
        .gap_1()
        .rounded(px(11.))
        .cursor_pointer()
        .text_xs()
        .bg(rgb(if behind { 0x7a4a12 } else { 0x2a2a2a }))
        .hover(|s| s.bg(rgb(if behind { 0x96601c } else { color::HOVER })))
        .child(div().w(px(8.)).h(px(8.)).rounded(px(4.)).bg(rgb(if behind { color::BOOST } else { 0xe5484d })))
        .child(label)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this: &mut T, _: &MouseDownEvent, window, cx| this.command(cmd::GO_LIVE, window, cx)),
        )
}

/// Barra de búsqueda + barra de herramientas al estilo MPC-HC.
pub fn controls_bar<T: Host>(
    state: &ControlState,
    st: &Status,
    fullscreen: bool,
    show_time: bool,
    bg: Rgba,
    cx: &mut Context<T>,
) -> Div {
    let (frac, time_label) = state.shown_seek(st);
    let vol_frac = (st.volume / 100.0).clamp(0.0, 1.0) as f32; // nunca pasa de lleno
    let boosted = st.volume > 100.5;

    // Marcas de capítulos
    let mut trough = div()
        .relative()
        .w_full()
        .h(px(10.))
        .bg(rgb(color::TROUGH))
        .border_1()
        .border_color(rgb(color::BORDER))
        .child(probe(state.seek_rect.clone()))
        .child(div().absolute().top_0().left_0().h_full().w(relative(frac)).bg(rgb(color::FILL)));
    if st.duration > 0.0 {
        for (t, _) in state.player.chapters().into_iter().filter(|(t, _)| *t > 0.5) {
            let f = (t / st.duration).clamp(0.0, 1.0) as f32;
            trough = trough.child(div().absolute().top_0().left(relative(f)).w(px(2.)).h_full().bg(rgba(0xffffffaa)));
        }
    }
    let trough = trough.child(
        div().absolute().top(px(-3.)).left(relative(frac)).w(px(3.)).h(px(14.)).bg(rgb(color::ACCENT)),
    );

    let seekbar = div()
        .id("seekbar")
        .h(px(SEEK_H))
        .px(px(6.))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, drag_start(Drag::Seek, cx))
        // Tiempo bajo el mouse, mostrado sobre el video
        .on_mouse_move(cx.listener(|this: &mut T, ev: &MouseMoveEvent, _, cx| {
            let s = this.state();
            if ev.pressed_button == Some(MouseButton::Left) && s.seeking() {
                s.apply(Drag::Seek, ev.position);
                cx.notify();
            }
            if let Some(f) = s.seek_fraction_at(ev.position) {
                s.player.hover_preview(Some(f));
            }
        }))
        .on_hover(cx.listener(|this: &mut T, hovered: &bool, _, _| {
            if !*hovered {
                this.state().player.hover_preview(None);
            }
        }))
        .child(trough);

    let volume = div()
        .w(px(90.))
        .h(px(22.))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, drag_start(Drag::Volume, cx))
        .child(
            div()
                .relative()
                .w_full()
                .h(px(6.))
                .bg(rgb(color::TROUGH))
                .border_1()
                .border_color(rgb(color::BORDER))
                .child(probe(state.volume_rect.clone()))
                .child(div().h_full().w(relative(vol_frac)).bg(rgb(color::ACCENT))),
        );

    let play = if st.paused || !st.loaded() { icon::PLAY } else { icon::PAUSE };
    let toolbar = div()
        .h(px(TOOLBAR_H))
        .px(px(4.))
        .flex()
        .items_center()
        .gap_1()
        .child(tool::<T>(play, cmd::PLAY_PAUSE, cx))
        .child(tool::<T>(icon::STOP, cmd::STOP, cx))
        .child(tool::<T>(icon::PREV, cmd::PREV, cx))
        .child(tool::<T>(icon::SLOWER, cmd::SLOWER, cx))
        .child(tool::<T>(icon::FASTER, cmd::FASTER, cx))
        .child(tool::<T>(icon::NEXT, cmd::NEXT, cx))
        .child(tool::<T>(icon::STEP, cmd::FRAME_STEP, cx))
        // Solo aparece en transmisiones en vivo (Twitch, etc.)
        .when(st.live, |d| d.child(live_button::<T>(st.live_lag, cx)))
        .child(div().flex_1())
        .when(show_time, |d| {
            d.child(
                div()
                    .px(px(8.))
                    .text_xs()
                    .text_color(rgb(color::DIM))
                    .child(time_label),
            )
        })
        .child(tool::<T>(if fullscreen { icon::WINDOWED } else { icon::FULLSCREEN }, cmd::FULLSCREEN, cx))
        .child(tool::<T>(if st.muted { icon::MUTE } else { icon::VOLUME }, cmd::MUTE, cx))
        .child(volume)
        .child(
            div()
                .ml(px(6.))
                .mr(px(4.))
                .w(px(48.))
                .h(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(color::TROUGH))
                .border_1()
                .border_color(rgb(color::BORDER))
                .text_xs()
                .text_color(rgb(if boosted { color::BOOST } else { color::TEXT }))
                .child(format!("{:.0} %", st.volume)),
        );

    div()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(bg)
        .border_t_1()
        .border_color(rgb(color::BORDER))
        .child(seekbar)
        .child(toolbar)
}

/// Agrega a `el` el seguimiento del arrastre de la barra de búsqueda y del volumen.
pub fn with_drag<T: Host>(el: Div, cx: &mut Context<T>) -> Div {
    el.on_mouse_move(cx.listener(|this: &mut T, ev: &MouseMoveEvent, _, cx| {
        let s = this.state();
        if let Some(drag) = s.drag {
            if ev.pressed_button == Some(MouseButton::Left) {
                s.apply(drag, ev.position);
                cx.notify();
            } else {
                s.finish_drag();
            }
        }
    }))
    .on_mouse_up(
        MouseButton::Left,
        cx.listener(|this: &mut T, _: &MouseUpEvent, _, cx| {
            let s = this.state();
            if s.drag.is_some() {
                s.finish_drag();
                cx.notify();
            }
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barra_sigue_el_mouse_mientras_arrastra() {
        let st = Status { pos: 10.0, duration: 100.0, ..Status::default() };
        let (idle, _) = shown_seek(None, &st);
        let (drag, label) = shown_seek(Some(0.75), &st);
        assert!((idle - 0.10).abs() < 0.001);
        assert!((drag - 0.75).abs() < 0.001);
        assert_eq!(label, "01:15 / 01:40");
    }
}
