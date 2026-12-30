//! Utilidades Win32: cursor, "siempre visible" y la ventana flotante de controles.

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// HWND nativo de una ventana de GPUI (0 si no estamos en Windows).
pub fn window_hwnd(window: &Window) -> isize {
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

#[cfg(windows)]
mod imp {
    use std::{cell::Cell, ptr::null_mut};
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        UI::{Input::KeyboardAndMouse::GetDoubleClickTime, WindowsAndMessaging::*},
    };

    /// Posición y tamaño de la ventana antes de entrar al mini reproductor.
    #[derive(Clone, Copy)]
    pub struct SavedPlacement {
        rect: RECT,
        maximized: bool,
    }

    /// Achica la ventana a un mini reproductor en la esquina inferior derecha,
    /// siempre visible. Devuelve la posición anterior para restaurarla.
    pub fn enter_mini(hwnd: isize, scale: f32) -> Option<SavedPlacement> {
        if hwnd == 0 {
            return None;
        }
        unsafe {
            let h = hwnd as HWND;
            let maximized = IsZoomed(h) != 0;
            if maximized {
                ShowWindow(h, SW_RESTORE);
            }
            let mut rect: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut rect);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
            let (w, hgt, margin) = ((480.0 * scale) as i32, (300.0 * scale) as i32, (16.0 * scale) as i32);
            let wa = mi.rcWork;
            SetWindowPos(h, HWND_TOPMOST, wa.right - w - margin, wa.bottom - hgt - margin, w, hgt, SWP_NOACTIVATE);
            Some(SavedPlacement { rect, maximized })
        }
    }

    pub fn leave_mini(hwnd: isize, saved: SavedPlacement, topmost: bool) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let h = hwnd as HWND;
            let r = saved.rect;
            let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
            SetWindowPos(h, after, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
            if saved.maximized {
                ShowWindow(h, SW_MAXIMIZE);
            }
        }
    }

    thread_local! {
        static CURSOR_HIDDEN: Cell<bool> = const { Cell::new(false) };
    }

    /// Muestra u oculta el cursor (ShowCursor usa un contador, así que evitamos repetir).
    pub fn set_cursor_visible(visible: bool) {
        CURSOR_HIDDEN.with(|hidden| {
            if hidden.get() != visible {
                return;
            }
            hidden.set(!visible);
            unsafe { ShowCursor(visible as i32) };
        });
    }

    /// Líneas que avanza un clic de la rueda según la configuración de Windows.
    pub fn wheel_scroll_lines() -> f32 {
        let mut lines: u32 = 3;
        unsafe {
            SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, &mut lines as *mut u32 as *mut _, 0);
        }
        // 0 o "una pantalla por clic" (u32::MAX): usamos el valor por defecto
        if lines == 0 || lines > 100 { 3.0 } else { lines as f32 }
    }

    /// Tiempo de doble clic configurado en Windows.
    pub fn double_click_time() -> std::time::Duration {
        let ms = unsafe { GetDoubleClickTime() };
        std::time::Duration::from_millis(ms.max(1) as u64)
    }

    /// Cuadro de error de Windows (en release no hay consola).
    pub fn error_box(title: &str, text: &str) {
        let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        unsafe {
            MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }

    /// Oculta la ventana de inmediato (para que cerrar se sienta instantáneo).
    pub fn hide_window(hwnd: isize) {
        if hwnd != 0 {
            unsafe { ShowWindow(hwnd as HWND, SW_HIDE) };
        }
    }

    pub fn set_topmost(hwnd: isize, on: bool) {
        if hwnd == 0 {
            return;
        }
        let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            SetWindowPos(hwnd as HWND, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Hace que la ventana de controles pertenezca a la principal (siempre encima
    /// de ella) y que no le robe el foco del teclado.
    pub fn setup_overlay(main: isize, overlay: isize) {
        if main == 0 || overlay == 0 {
            return;
        }
        unsafe {
            let ov = overlay as HWND;
            SetWindowLongPtrW(ov, GWLP_HWNDPARENT, main);
            let ex = GetWindowLongPtrW(ov, GWL_EXSTYLE);
            SetWindowLongPtrW(ov, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE as isize);
            SetWindowPos(ov, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
    }

    /// Coloca la ventana de controles en el borde inferior de la principal y la muestra.
    pub fn show_overlay(main: isize, overlay: isize, height: f32, scale: f32) {
        if main == 0 || overlay == 0 {
            return;
        }
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(main as HWND, &mut r) == 0 {
                return;
            }
            let h = (height * scale).round() as i32;
            SetWindowPos(
                overlay as HWND,
                null_mut(),
                r.left,
                r.bottom - h,
                r.right - r.left,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

}

// ---------- Una sola instancia ----------
#[cfg(windows)]
mod instance {
    use std::{
        path::Path,
        ptr::{null, null_mut},
        sync::Mutex,
        time::Duration,
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM},
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::WindowsAndMessaging::*,
    };

    const CLASS: &str = "FoxyPlayerInstance";
    const MAGIC: usize = 0xF0C5;
    static INCOMING: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// Si ya hay una instancia abierta, le envía el archivo (o solo la trae al
    /// frente si no hay archivo) y devuelve true para que esta termine.
    pub fn forward_to_running_instance(file: Option<&Path>) -> bool {
        unsafe {
            // El mutex queda tomado durante toda la vida de la primera instancia
            CreateMutexW(null(), 0, wide("Local\\FoxyPlayerSingleInstance").as_ptr());
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return false;
            }
            // La otra instancia puede estar recién arrancando: esperamos su ventana
            let class = wide(CLASS);
            let mut target: HWND = null_mut();
            for _ in 0..60 {
                target = FindWindowExW(HWND_MESSAGE, null_mut(), class.as_ptr(), null());
                if !target.is_null() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if target.is_null() {
                return false; // no respondió: abrimos esta normalmente
            }
            let text = file
                .map(|f| std::path::absolute(f).unwrap_or_else(|_| f.to_path_buf()))
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default();
            let data: Vec<u16> = text.encode_utf16().collect();
            let cds = COPYDATASTRUCT {
                dwData: MAGIC,
                cbData: (data.len() * 2) as u32,
                lpData: data.as_ptr() as *mut _,
            };
            // Permite que la otra instancia se ponga en primer plano
            let mut pid = 0u32;
            GetWindowThreadProcessId(target, &mut pid);
            AllowSetForegroundWindow(pid);
            SendMessageW(target, WM_COPYDATA, 0, &cds as *const COPYDATASTRUCT as LPARAM);
            true
        }
    }

    unsafe extern "system" fn instance_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_COPYDATA && lp != 0 {
            let cds = unsafe { &*(lp as *const COPYDATASTRUCT) };
            if cds.dwData == MAGIC {
                let text = if cds.lpData.is_null() || cds.cbData == 0 {
                    String::new()
                } else {
                    let s = unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) };
                    String::from_utf16_lossy(s)
                };
                if let Ok(mut q) = INCOMING.lock() {
                    q.push(text);
                }
                return 1;
            }
        }
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    /// Ventana invisible (solo mensajes) que recibe los videos de otras instancias.
    pub fn start_instance_listener() {
        unsafe {
            let hinstance = GetModuleHandleW(null());
            let class = wide(CLASS);
            let wc = WNDCLASSW {
                lpfnWndProc: Some(instance_proc),
                hInstance: hinstance,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            CreateWindowExW(0, class.as_ptr(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), hinstance, null());
        }
    }

    /// Archivos recibidos desde otras instancias ("" = solo traer al frente).
    pub fn take_incoming() -> Vec<String> {
        INCOMING.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
    }

    pub fn bring_to_front(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let h = hwnd as HWND;
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h);
        }
    }
}

#[cfg(not(windows))]
mod instance {
    pub fn forward_to_running_instance(_file: Option<&std::path::Path>) -> bool {
        false
    }
    pub fn start_instance_listener() {}
    pub fn take_incoming() -> Vec<String> {
        Vec::new()
    }
    pub fn bring_to_front(_hwnd: isize) {}
}

pub use instance::*;

#[cfg(not(windows))]
mod imp {
    #[derive(Clone, Copy)]
    pub struct SavedPlacement;
    pub fn enter_mini(_hwnd: isize, _scale: f32) -> Option<SavedPlacement> {
        None
    }
    pub fn leave_mini(_hwnd: isize, _saved: SavedPlacement, _topmost: bool) {}
    pub fn set_cursor_visible(_visible: bool) {}
    pub fn wheel_scroll_lines() -> f32 {
        3.0
    }
    pub fn double_click_time() -> std::time::Duration {
        std::time::Duration::from_millis(500)
    }
    pub fn error_box(title: &str, text: &str) {
        eprintln!("{title}: {text}");
    }
    pub fn hide_window(_hwnd: isize) {}
    pub fn set_topmost(_hwnd: isize, _on: bool) {}
    pub fn setup_overlay(_main: isize, _overlay: isize) {}
    pub fn show_overlay(_main: isize, _overlay: isize, _height: f32, _scale: f32) {}
}

pub use imp::*;
