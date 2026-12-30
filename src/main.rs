#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod controls;
mod files;
mod integration;
mod menu;
mod overlay;
mod player;
mod prefs;
mod thumbs;
mod tools;
mod trace;
mod update;
mod ui;
mod video_host;
mod win;

use gpui::{App, Bounds, Pixels, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px, size};
use gpui_platform::application;
use std::{path::PathBuf, rc::Rc};

fn main() {
    // Permite abrir un archivo pasado por línea de comandos ("Abrir con…")
    trace::start();
    let initial_file = std::env::args_os().nth(1).map(PathBuf::from);

    // Una sola instancia: si ya hay un Foxy Player abierto, le pasamos el video y salimos
    if win::forward_to_running_instance(initial_file.as_deref()) {
        return;
    }
    menu::enable_dark_menus();

    application().run(move |cx: &mut App| {
        win::start_instance_listener();
        // Salir cuando se cierra la ventana principal (la de controles va y viene)
        cx.on_window_closed(|cx, _| {
            if cx.windows().iter().all(|w| w.downcast::<ui::PlayerView>().is_none()) {
                cx.quit();
            }
        })
        .detach();

        let config = config::Config::load();
        let window_bounds = restore_window_bounds(cx, &config);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(window_bounds),
                titlebar: Some(TitlebarOptions {
                    title: Some("Foxy Player".into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(480.), px(320.))),
                ..Default::default()
            },
            move |window, cx| {
                let hwnd = win::window_hwnd(window);
                let host = video_host::VideoHost::new(hwnd);
                trace::mark("ventana creada, configuración cargada");
                let player = match player::Player::new(host.wid(), &config) {
                    Ok(p) => Rc::new(p),
                    Err(e) => {
                        win::error_box(
                            "Foxy Player",
                            &format!(
                                "No se pudo iniciar el reproductor.\n\n{e}\n\n\
                                 Comprueba que libmpv-2.dll esté junto a foxy-player.exe, o reinstala Foxy Player."
                            ),
                        );
                        std::process::exit(1);
                    }
                };
                trace::mark("mpv iniciado");
                cx.new(|cx| ui::PlayerView::new(player, host, hwnd, initial_file, config, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
        trace::mark("GPUI listo");
    });
}

/// Posición y tamaño con que debe abrirse la ventana: los últimos usados, pero
/// corregidos para que siempre queden dentro de una pantalla disponible (por
/// ejemplo, si se desconectó un monitor o cambió la resolución).
fn restore_window_bounds(cx: &App, config: &config::Config) -> WindowBounds {
    let default = Bounds::centered(None, size(px(1100.), px(680.)), cx);
    let Some((x, y, w, h)) = config.window else { return WindowBounds::Windowed(default) };

    let areas: Vec<Bounds<Pixels>> = cx.displays().iter().map(|d| d.visible_bounds()).collect();
    let primary = cx.primary_display().map(|d| d.visible_bounds()).or_else(|| areas.first().copied());
    let Some(primary) = primary else { return WindowBounds::Windowed(default) };

    // Tamaño razonable y que quepa en la pantalla
    let mut width = w.max(480.);
    let mut height = h.max(320.);
    let mut origin = (x, y);

    // La franja de la barra de título tiene que verse en alguna pantalla para poder arrastrar la ventana
    let strip = Bounds { origin: point(px(x), px(y)), size: size(px(width), px(40.)) };
    let host_area = areas.iter().copied().find(|a| {
        let i = a.intersect(&strip);
        f32::from(i.size.width) >= 120.0 && f32::from(i.size.height) >= 24.0
    });

    let area = match host_area {
        Some(a) => a,
        None => {
            // Quedó fuera de todas las pantallas: centrarla en la principal
            origin = (
                f32::from(primary.origin.x) + (f32::from(primary.size.width) - width) / 2.0,
                f32::from(primary.origin.y) + (f32::from(primary.size.height) - height) / 2.0,
            );
            primary
        }
    };

    let (ax, ay) = (f32::from(area.origin.x), f32::from(area.origin.y));
    let (aw, ah) = (f32::from(area.size.width), f32::from(area.size.height));
    width = width.min(aw);
    height = height.min(ah);
    // Que la barra de título nunca quede por encima del borde superior ni la ventana fuera por los lados
    origin.0 = origin.0.clamp(ax, (ax + aw - width).max(ax));
    origin.1 = origin.1.clamp(ay, (ay + ah - height).max(ay));

    let bounds = Bounds { origin: point(px(origin.0), px(origin.1)), size: size(px(width), px(height)) };
    if config.window_maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }
}
