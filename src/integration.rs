//! Integración con Windows:
//! - Controles multimedia del sistema (teclas de medios y el panel de Windows
//!   con el título del video).
//! - Botones anterior / reproducir / siguiente en la vista previa de la barra
//!   de tareas, y progreso del video en el ícono.

use std::sync::Mutex;

/// Comandos que llegan desde Windows; la ventana principal los ejecuta.
static COMMANDS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn push(id: u32) {
    if let Ok(mut q) = COMMANDS.lock() {
        q.push(id);
    }
}

pub fn take_commands() -> Vec<u32> {
    COMMANDS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

pub struct MediaState<'a> {
    pub loaded: bool,
    pub playing: bool,
    pub title: &'a str,
    pub pos: f64,
    pub duration: f64,
}

#[cfg(windows)]
mod imp {
    use super::{MediaState, push};
    use crate::controls::cmd;
    use windows::{
        Foundation::TypedEventHandler,
        Media::{
            MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
            SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
        },
        Win32::{
            Foundation::{HINSTANCE, HWND},
            System::{
                Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
                LibraryLoader::GetModuleHandleW,
                WinRT::ISystemMediaTransportControlsInterop,
            },
            UI::{
                Shell::{
                    ITaskbarList3, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED, THB_FLAGS, THB_ICON,
                    THB_TOOLTIP, THBF_ENABLED, THUMBBUTTON, TaskbarList,
                },
                WindowsAndMessaging::{HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW},
            },
        },
        core::{HSTRING, PCWSTR, Ref, factory},
    };

    // Ids de los botones de la barra de tareas (llegan en WM_COMMAND)
    const BTN_PREV: u32 = 1;
    const BTN_PLAY: u32 = 2;
    const BTN_NEXT: u32 = 3;
    // Ids de los íconos incrustados en el .exe (build.rs)
    const ICON_IDS: [u16; 4] = [101, 102, 103, 104]; // anterior, play, pausa, siguiente

    pub struct Integration {
        hwnd: HWND,
        smtc: Option<SystemMediaTransportControls>,
        taskbar: Option<ITaskbarList3>,
        icons: [HICON; 4],
        buttons_added: bool,
        last_title: String,
        last_status: Option<(bool, bool)>,
        last_progress: Option<(u64, u64, i32)>,
    }

    fn load_icon(id: u16) -> HICON {
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else { return HICON::default() };
            LoadImageW(Some(HINSTANCE(module.0)), PCWSTR(id as usize as *const u16), IMAGE_ICON, 16, 16, LR_DEFAULTCOLOR)
                .map(|h| HICON(h.0))
                .unwrap_or_default()
        }
    }

    fn create_smtc(hwnd: HWND) -> windows::core::Result<SystemMediaTransportControls> {
        let interop: ISystemMediaTransportControlsInterop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let smtc: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd)? };
        smtc.SetIsEnabled(true)?;
        smtc.SetIsPlayEnabled(true)?;
        smtc.SetIsPauseEnabled(true)?;
        smtc.SetIsStopEnabled(true)?;
        smtc.SetIsNextEnabled(true)?;
        smtc.SetIsPreviousEnabled(true)?;
        let handler = TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(
            |_, args: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                if let Ok(args) = args.ok() {
                    let b = args.Button()?;
                    let id = if b == SystemMediaTransportControlsButton::Play {
                        cmd::PLAY
                    } else if b == SystemMediaTransportControlsButton::Pause {
                        cmd::PAUSE
                    } else if b == SystemMediaTransportControlsButton::Stop {
                        cmd::STOP
                    } else if b == SystemMediaTransportControlsButton::Next {
                        cmd::NEXT
                    } else if b == SystemMediaTransportControlsButton::Previous {
                        cmd::PREV
                    } else {
                        return Ok(());
                    };
                    push(id);
                }
                Ok(())
            },
        );
        smtc.ButtonPressed(&handler)?;
        Ok(smtc)
    }

    impl Integration {
        pub fn new(hwnd: isize) -> Self {
            let h = HWND(hwnd as *mut _);
            if hwnd != 0 {
                subclass::install(hwnd);
            }
            let smtc = if hwnd != 0 { create_smtc(h).ok() } else { None };
            let taskbar: Option<ITaskbarList3> =
                unsafe { CoCreateInstance(&TaskbarList, None::<&windows::core::IUnknown>, CLSCTX_INPROC_SERVER) }.ok();
            if let Some(tb) = &taskbar {
                let _ = unsafe { tb.HrInit() };
            }
            Self {
                hwnd: h,
                smtc,
                taskbar,
                icons: ICON_IDS.map(load_icon),
                buttons_added: false,
                last_title: String::new(),
                last_status: None,
                last_progress: None,
            }
        }

        fn buttons(&self, playing: bool) -> [THUMBBUTTON; 3] {
            let make = |id: u32, icon: HICON, tip: &str| {
                let mut b = THUMBBUTTON {
                    dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                    iId: id,
                    hIcon: icon,
                    dwFlags: THBF_ENABLED,
                    ..Default::default()
                };
                for (i, c) in tip.encode_utf16().take(259).enumerate() {
                    b.szTip[i] = c;
                }
                b
            };
            let (icon, tip) = if playing { (self.icons[2], "Pausa") } else { (self.icons[1], "Reproducir") };
            [
                make(BTN_PREV, self.icons[0], "Anterior"),
                make(BTN_PLAY, icon, tip),
                make(BTN_NEXT, self.icons[3], "Siguiente"),
            ]
        }

        /// Se llama periódicamente con el estado actual del reproductor.
        pub fn update(&mut self, s: &MediaState) {
            let status = (s.loaded, s.playing);
            let status_changed = self.last_status != Some(status);

            if let Some(smtc) = &self.smtc {
                if status_changed {
                    let value = if !s.loaded {
                        MediaPlaybackStatus::Closed
                    } else if s.playing {
                        MediaPlaybackStatus::Playing
                    } else {
                        MediaPlaybackStatus::Paused
                    };
                    let _ = smtc.SetPlaybackStatus(value);
                }
                if s.title != self.last_title {
                    if let Ok(du) = smtc.DisplayUpdater() {
                        let _ = du.SetType(MediaPlaybackType::Video);
                        if let Ok(vp) = du.VideoProperties() {
                            let _ = vp.SetTitle(&HSTRING::from(s.title));
                        }
                        let _ = du.Update();
                    }
                }
            }

            if let Some(tb) = &self.taskbar {
                // Los botones solo se pueden agregar cuando ya existe el botón de la barra de tareas
                if !self.buttons_added {
                    self.buttons_added = unsafe { tb.ThumbBarAddButtons(self.hwnd, &self.buttons(s.playing)) }.is_ok();
                } else if status_changed {
                    let _ = unsafe { tb.ThumbBarUpdateButtons(self.hwnd, &self.buttons(s.playing)) };
                }

                let state = if !s.loaded || s.duration <= 0.0 {
                    TBPF_NOPROGRESS
                } else if s.playing {
                    TBPF_NORMAL
                } else {
                    TBPF_PAUSED
                };
                let progress = (s.pos.max(0.0) as u64, s.duration.max(0.0) as u64, state.0);
                if self.last_progress != Some(progress) {
                    unsafe {
                        let _ = tb.SetProgressState(self.hwnd, state);
                        if state != TBPF_NOPROGRESS {
                            let _ = tb.SetProgressValue(self.hwnd, progress.0, progress.1.max(1));
                        }
                    }
                    self.last_progress = Some(progress);
                }
            }

            self.last_status = Some(status);
            if s.title != self.last_title {
                self.last_title = s.title.to_string();
            }
        }
    }

    /// Intercepta en la ventana principal los clics en los botones de la barra
    /// de tareas y las teclas multimedia (WM_APPCOMMAND).
    mod subclass {
        use super::super::push;
        use crate::controls::cmd;
        use windows_sys::Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            UI::{
                Shell::{DefSubclassProc, SetWindowSubclass},
                WindowsAndMessaging::{WM_APPCOMMAND, WM_COMMAND},
            },
        };

        const THBN_CLICKED: usize = 0x1800;

        unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
            match msg {
                WM_COMMAND if (wp >> 16) & 0xFFFF == THBN_CLICKED => {
                    match (wp & 0xFFFF) as u32 {
                        super::BTN_PREV => push(cmd::PREV),
                        super::BTN_PLAY => push(cmd::PLAY_PAUSE),
                        super::BTN_NEXT => push(cmd::NEXT),
                        _ => {}
                    }
                    return 0;
                }
                WM_APPCOMMAND => {
                    let id = match ((lp as usize) >> 16) & 0x0FFF {
                        14 => Some(cmd::PLAY_PAUSE),
                        46 => Some(cmd::PLAY),
                        47 => Some(cmd::PAUSE),
                        13 => Some(cmd::STOP),
                        11 => Some(cmd::NEXT),
                        12 => Some(cmd::PREV),
                        _ => None,
                    };
                    if let Some(id) = id {
                        push(id);
                        return 1;
                    }
                }
                _ => {}
            }
            unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
        }

        pub fn install(hwnd: isize) {
            unsafe {
                SetWindowSubclass(hwnd as HWND, Some(proc_), 1, 0);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::MediaState;
    pub struct Integration;
    impl Integration {
        pub fn new(_hwnd: isize) -> Self {
            Self
        }
        pub fn update(&mut self, _s: &MediaState) {}
    }
}

pub use imp::Integration;
