//! Ventana hija nativa donde mpv dibuja el video con Direct3D 11.
//! Está deshabilitada y es "transparente" al mouse, así los clics y la rueda
//! llegan a GPUI (pausa, pantalla completa, volumen).

#[cfg(windows)]
mod imp {
    use std::{
        cell::Cell,
        ptr::{null, null_mut},
        sync::{
            Once,
            atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering::Relaxed},
        },
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    };

    type Placement = (i32, i32, i32, i32, bool);

    // Estado compartido con el procedimiento de la ventana principal (ver `resize_proc`)
    static HOST: AtomicIsize = AtomicIsize::new(0);
    static INNER: AtomicIsize = AtomicIsize::new(0);
    static SHOWN: AtomicBool = AtomicBool::new(false);
    /// Márgenes del video dentro del área cliente: izquierda, arriba, derecha, abajo
    static INSETS: [AtomicI32; 4] = [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)];

    /// Mientras se arrastra el borde de la ventana, Windows avisa con WM_SIZE en cada
    /// paso. Moviendo el video aquí mismo, sin esperar a que GPUI redibuje la interfaz,
    /// el video acompaña al borde en lugar de ir un paso atrás.
    unsafe extern "system" fn resize_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
        if msg == WM_SIZE && wp != SIZE_MINIMIZED as usize && SHOWN.load(Relaxed) {
            let (cw, ch) = ((lp as usize & 0xFFFF) as i32, ((lp as usize >> 16) & 0xFFFF) as i32);
            let host = HOST.load(Relaxed) as HWND;
            if !host.is_null() && cw > 0 && ch > 0 {
                let (left, top) = (INSETS[0].load(Relaxed), INSETS[1].load(Relaxed));
                let w = (cw - left - INSETS[2].load(Relaxed)).max(1);
                let h = (ch - top - INSETS[3].load(Relaxed)).max(1);
                unsafe {
                    SetWindowPos(host, null_mut(), left, top, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS);
                    let inner = INNER.load(Relaxed) as HWND;
                    if !inner.is_null() {
                        SetWindowPos(
                            inner,
                            null_mut(),
                            0,
                            0,
                            w,
                            h,
                            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_ASYNCWINDOWPOS,
                        );
                    }
                }
            }
        }
        unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_NCHITTEST {
            return -1; // HTTRANSPARENT: el mouse pasa a la ventana padre
        }
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    pub struct VideoHost {
        parent: HWND,
        hwnd: HWND,
        /// Ventana que mpv crea dentro de la nuestra (se busca la primera vez que existe)
        inner: Cell<HWND>,
        last: Cell<Option<Placement>>,
    }

    impl VideoHost {
        pub fn new(parent: isize) -> Self {
            static REGISTER: Once = Once::new();
            let class = wide("FoxyPlayerVideoHost");
            unsafe {
                let hinstance = GetModuleHandleW(null());
                REGISTER.call_once(|| {
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(wndproc),
                        hInstance: hinstance,
                        hbrBackground: GetStockObject(BLACK_BRUSH) as HBRUSH,
                        lpszClassName: class.as_ptr(),
                        ..std::mem::zeroed()
                    };
                    RegisterClassW(&wc);
                });
                let hwnd = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    null(),
                    WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN | WS_DISABLED,
                    0,
                    0,
                    1,
                    1,
                    parent as HWND,
                    null_mut(),
                    hinstance,
                    null(),
                );
                if !hwnd.is_null() && parent != 0 {
                    HOST.store(hwnd as isize, Relaxed);
                    SetWindowSubclass(parent as HWND, Some(resize_proc), 2, 0);
                }
                Self { parent: parent as HWND, hwnd, inner: Cell::new(null_mut()), last: Cell::new(None) }
            }
        }

        /// Valor para la opción `wid` de mpv.
        pub fn wid(&self) -> i64 {
            self.hwnd as isize as i64
        }

        /// Posiciona la ventana en píxeles físicos (solo llama a Win32 si cambió algo).
        pub fn place(&self, x: i32, y: i32, w: i32, h: i32, visible: bool) {
            let p = (x, y, w.max(1), h.max(1), visible);
            if self.hwnd.is_null() || self.last.get() == Some(p) {
                return;
            }
            self.last.set(Some(p));
            let show = if visible { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            unsafe {
                SetWindowPos(self.hwnd, null_mut(), p.0, p.1, p.2, p.3, SWP_NOZORDER | SWP_NOACTIVATE | show);
            }
            self.resize_inner(p.2, p.3);

            // Recordamos cuánto espacio hay alrededor del video para `resize_proc`
            unsafe {
                let mut rc: RECT = std::mem::zeroed();
                if GetClientRect(self.parent, &mut rc) != 0 {
                    INSETS[0].store(p.0, Relaxed);
                    INSETS[1].store(p.1, Relaxed);
                    INSETS[2].store((rc.right - (p.0 + p.2)).max(0), Relaxed);
                    INSETS[3].store((rc.bottom - (p.1 + p.3)).max(0), Relaxed);
                }
            }
            SHOWN.store(visible, Relaxed);
        }

        /// mpv solo se entera de que su ventana contenedora cambió de tamaño cuando
        /// revisa sus eventos (al ritmo de los fotogramas del video), y por eso el
        /// video se agrandaba a saltos. Le fijamos el tamaño nosotros, de inmediato.
        fn resize_inner(&self, w: i32, h: i32) {
            unsafe {
                if self.inner.get().is_null() {
                    self.inner.set(FindWindowExW(self.hwnd, null_mut(), null(), null()));
                }
                let inner = self.inner.get();
                INNER.store(inner as isize, Relaxed);
                if !inner.is_null() {
                    // ASYNCWINDOWPOS: no bloquea la interfaz esperando al hilo de mpv
                    SetWindowPos(
                        inner,
                        null_mut(),
                        0,
                        0,
                        w,
                        h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_ASYNCWINDOWPOS,
                    );
                }
            }
        }
    }

    impl Drop for VideoHost {
        fn drop(&mut self) {
            if !self.hwnd.is_null() {
                unsafe { DestroyWindow(self.hwnd) };
            }
        }
    }
}

// En otros sistemas mpv abre su propia ventana (útil solo para pruebas).
#[cfg(not(windows))]
mod imp {
    pub struct VideoHost;
    impl VideoHost {
        pub fn new(_parent: isize) -> Self { Self }
        pub fn wid(&self) -> i64 { 0 }
        pub fn place(&self, _x: i32, _y: i32, _w: i32, _h: i32, _visible: bool) {}
    }
}

pub use imp::VideoHost;
