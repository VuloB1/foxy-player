//! Ventana flotante con los controles, visible en pantalla completa cuando
//! el mouse llega al borde inferior. Es una ventana aparte para poder
//! dibujarse encima del video.

use crate::{
    controls::{self, ControlState, Host, color},
    player::{Player, Status},
    ui::PlayerView,
};
use gpui::{Context, Window, WindowHandle, div, prelude::*, rgb, rgba};
use std::{rc::Rc, time::Duration};

pub const OVERLAY_H: f32 = controls::SEEK_H + controls::TOOLBAR_H + 2.0;

pub struct Overlay {
    main: WindowHandle<PlayerView>,
    state: ControlState,
    last_ui: Option<Status>,
}

impl Overlay {
    pub fn new(main: WindowHandle<PlayerView>, player: Rc<Player>, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let alive = this.update(cx, |this, cx| {
                    let st = this.state.player.status();
                    if this.last_ui.as_ref().is_none_or(|prev| st.ui_differs(prev)) {
                        this.last_ui = Some(st);
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self { main, state: ControlState::new(player), last_ui: None }
    }
}

impl Host for Overlay {
    fn state(&mut self) -> &mut ControlState {
        &mut self.state
    }

    /// Los comandos se ejecutan en la ventana principal (pantalla completa, etc.)
    fn command(&mut self, id: u32, _: &mut Window, cx: &mut Context<Self>) {
        let main = self.main.clone();
        let _ = main.update(cx, |view, window, cx| view.run(id, window, cx));
        cx.notify();
    }
}

impl Render for Overlay {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = if self.state.seeking() {
            self.last_ui.clone().unwrap_or_else(|| self.state.player.status())
        } else {
            self.state.player.status()
        };
        let bar = controls::controls_bar(&self.state, &st, true, true, rgba(0x1b1b1be6), cx);
        let root = div().size_full().flex().flex_col().justify_end().text_color(rgb(color::TEXT)).text_sm().child(bar);
        controls::with_drag(root, cx)
    }
}
