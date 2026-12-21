//! Ventana de preferencias.

use crate::{
    controls::{Rect, color, probe},
    ui::PlayerView,
};
use gpui::{
    Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, WindowHandle,
    div, prelude::*, px, relative, rgb,
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum Pref {
    AudioLang,
    SubLang,
    SubSize,
    Smooth,
    Anime4k,
    Hwdec,
    Thumbs,
    Normalize,
    LiveLatency,
    AutoNext,
    OnTop,
}

/// Idiomas: (nombre, códigos de mpv)
pub const LANGS: [(&str, &str); 4] =
    [("Del archivo", ""), ("Español", "spa,es,es-419"), ("Inglés", "eng,en"), ("Japonés", "jpn,ja")];
pub const SUB_SIZES: [(&str, f64); 4] = [("Pequeño", 0.8), ("Normal", 1.0), ("Grande", 1.25), ("Muy grande", 1.5)];

const YES_NO: &[&str] = &["No", "Sí"];

struct Row {
    pref: Pref,
    label: &'static str,
    help: &'static str,
    options: &'static [&'static str],
}

const SECTIONS: &[(&str, &[Row])] = &[
    (
        "Idiomas y subtítulos",
        &[
            Row {
                pref: Pref::AudioLang,
                label: "Audio preferido",
                help: "Se elige solo cuando el video trae ese idioma",
                options: &["Del archivo", "Español", "Inglés", "Japonés"],
            },
            Row {
                pref: Pref::SubLang,
                label: "Subtítulos preferidos",
                help: "Se activan solos cuando el video los trae",
                options: &["Automático", "Español", "Inglés", "Japonés"],
            },
            Row {
                pref: Pref::SubSize,
                label: "Tamaño de subtítulos",
                help: "También con Alt + ↑ / ↓ mientras ves un video",
                options: &["Pequeño", "Normal", "Grande", "Muy grande"],
            },
        ],
    ),
    (
        "Imagen",
        &[
            Row {
                pref: Pref::Smooth,
                label: "Movimiento fluido",
                help: "Interpola fotogramas para que los paneos se vean suaves",
                options: YES_NO,
            },
            Row {
                pref: Pref::Anime4k,
                label: "Anime4K",
                help: "Mejora el reescalado de anime usando la tarjeta gráfica",
                options: &["No", "Rápido", "Calidad"],
            },
            Row {
                pref: Pref::Hwdec,
                label: "Decodificación por hardware",
                help: "Usa la tarjeta gráfica para decodificar (menos consumo)",
                options: YES_NO,
            },
        ],
    ),
    (
        "Audio",
        &[Row {
            pref: Pref::Normalize,
            label: "Normalizar volumen",
            help: "Sube los diálogos y suaviza los ruidos fuertes",
            options: YES_NO,
        }],
    ),
    (
        "Reproducción",
        &[
            Row {
                pref: Pref::AutoNext,
                label: "Al terminar un video",
                help: "Seguir con el siguiente archivo de la carpeta",
                options: &["Detener", "Siguiente"],
            },
            Row {
                pref: Pref::Thumbs,
                label: "Miniaturas en la barra",
                help: "Vista previa del video al pasar el mouse por la barra de búsqueda",
                options: &["No", "Pequeñas", "Medianas", "Grandes"],
            },
            Row {
                pref: Pref::LiveLatency,
                label: "Latencia de directos",
                help: "Baja: empieza más cerca del borde de la transmisión (Twitch). Se aplica al abrirla",
                options: &["Normal", "Baja"],
            },
            Row {
                pref: Pref::OnTop,
                label: "Siempre visible",
                help: "La ventana queda encima de las demás",
                options: YES_NO,
            },
        ],
    ),
];

pub struct Preferences {
    main: WindowHandle<PlayerView>,
    /// Barra de nitidez
    sharpen_rect: Rect,
    dragging: bool,
    last_apply: Instant,
}

impl Preferences {
    pub fn new(main: WindowHandle<PlayerView>) -> Self {
        Self { main, sharpen_rect: Rect::default(), dragging: false, last_apply: Instant::now() }
    }

    /// Aplica la nitidez según dónde está el mouse sobre la barra (en pasos de 5 %).
    /// Durante el arrastre se limita a unas 15 veces por segundo; al soltar se guarda.
    fn apply_sharpen(&mut self, pos: Point<Pixels>, finished: bool, cx: &mut Context<Self>) {
        if !finished && self.last_apply.elapsed() < Duration::from_millis(60) {
            return;
        }
        let b = self.sharpen_rect.get();
        let width = f32::from(b.size.width);
        if width <= 0.0 {
            return;
        }
        let f = ((f32::from(pos.x) - f32::from(b.origin.x)) / width).clamp(0.0, 1.0);
        let percent = ((f * 20.0).round() * 5.0) as u8;
        self.last_apply = Instant::now();
        let main = self.main;
        let _ = main.update(cx, |view, _, cx| view.set_sharpen(percent, finished, false, cx));
        cx.notify();
    }

    /// Fila con la barra deslizante de nitidez estilo FSR.
    fn sharpen_row(&self, value: u8, cx: &mut Context<Self>) -> Div {
        let label = if value == 0 { "Desactivada".to_string() } else { format!("{value} %") };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .py(px(6.))
            .border_b_1()
            .border_color(rgb(color::BORDER))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().text_sm().child("Nitidez (estilo FSR)"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(color::DIM))
                            .child("Afila la imagen: útil en videos suaves, sobre todo en un monitor 1440p"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(180.))
                            .h(px(24.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                    this.dragging = true;
                                    this.apply_sharpen(ev.position, false, cx);
                                }),
                            )
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(8.))
                                    .rounded(px(4.))
                                    .bg(rgb(color::TROUGH))
                                    .border_1()
                                    .border_color(rgb(color::BORDER))
                                    .child(probe(self.sharpen_rect.clone()))
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(value as f32 / 100.0))
                                            .rounded(px(4.))
                                            .bg(rgb(color::ACCENT)),
                                    ),
                            ),
                    )
                    .child(div().w(px(84.)).text_xs().text_color(rgb(color::DIM)).child(label)),
            )
    }

    fn option(&self, pref: Pref, index: usize, label: &'static str, selected: bool, cx: &mut Context<Self>) -> Div {
        div()
            .px(px(10.))
            .py(px(4.))
            .rounded(px(4.))
            .cursor_pointer()
            .text_xs()
            .bg(rgb(if selected { color::ACCENT } else { 0x2c2c2c }))
            .when(!selected, |d| d.hover(|s| s.bg(rgb(color::HOVER))))
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    let main = this.main;
                    let _ = main.update(cx, |view, window, cx| view.set_pref(pref, index, window, cx));
                    cx.notify();
                }),
            )
    }
}

impl Render for Preferences {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Valores actuales, leídos de la ventana principal
        let current: Vec<usize> = SECTIONS
            .iter()
            .flat_map(|(_, rows)| rows.iter())
            .map(|r| self.main.read(cx).map(|v| v.pref_index(r.pref)).unwrap_or(0))
            .collect();

        let sharpen = self.main.read(cx).map(|v| v.sharpen()).unwrap_or(0);
        let mut body = div().id("prefs").size_full().overflow_y_scroll().p(px(20.)).flex().flex_col().gap_3();
        let mut k = 0;
        for (title, rows) in SECTIONS {
            let mut section = div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_sm().text_color(rgb(color::ACCENT)).child(*title));
            for row in rows.iter() {
                let selected = current[k];
                k += 1;
                let mut options = div().flex().flex_wrap().gap_1();
                for (i, opt) in row.options.iter().enumerate() {
                    options = options.child(self.option(row.pref, i, opt, i == selected, cx));
                }
                section = section.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .py(px(6.))
                        .border_b_1()
                        .border_color(rgb(color::BORDER))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().child(row.label))
                                .child(div().text_xs().text_color(rgb(color::DIM)).child(row.help)),
                        )
                        .child(options),
                );
            }
            if *title == "Imagen" {
                section = section.child(self.sharpen_row(sharpen, cx));
            }
            body = body.child(section);
        }

        // El arrastre de la barra de nitidez se sigue en toda la ventana
        div()
            .size_full()
            .bg(rgb(color::PANEL))
            .text_color(rgb(color::TEXT))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.dragging {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.apply_sharpen(ev.position, false, cx);
                    } else {
                        this.dragging = false;
                        this.apply_sharpen(ev.position, true, cx);
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                    if this.dragging {
                        this.dragging = false;
                        this.apply_sharpen(ev.position, true, cx);
                    }
                }),
            )
            .child(body)
    }
}
