//! Menús emergentes nativos de Windows en modo oscuro.
//! Se usan para la barra de menú y el clic derecho: como son ventanas propias
//! del sistema, se dibujan por encima del video (que es una ventana hija).

pub enum Item {
    Cmd { id: u32, label: String, checked: bool, enabled: bool },
    Sub { label: String, items: Vec<Item> },
    Sep,
}

impl Item {
    pub fn cmd(id: u32, label: impl Into<String>) -> Self {
        Item::Cmd { id, label: label.into(), checked: false, enabled: true }
    }
    pub fn sub(label: impl Into<String>, items: Vec<Item>) -> Self {
        Item::Sub { label: label.into(), items }
    }
    pub fn checked(mut self, value: bool) -> Self {
        if let Item::Cmd { checked, .. } = &mut self {
            *checked = value;
        }
        self
    }
    pub fn enabled(mut self, value: bool) -> Self {
        if let Item::Cmd { enabled, .. } = &mut self {
            *enabled = value;
        }
        self
    }
}

#[cfg(windows)]
mod imp {
    use super::Item;
    use std::ptr::null;
    use windows_sys::Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::ClientToScreen,
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::WindowsAndMessaging::*,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// Activa el tema oscuro en los menús (API de uxtheme no documentada pero muy usada).
    pub fn enable_dark_menus() {
        unsafe {
            let lib = LoadLibraryW(wide("uxtheme.dll").as_ptr());
            if lib.is_null() {
                return;
            }
            // Ordinal 135 = SetPreferredAppMode, 136 = FlushMenuThemes
            if let Some(f) = GetProcAddress(lib, 135usize as *const u8) {
                let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
                set_mode(2); // ForceDark
            }
            if let Some(f) = GetProcAddress(lib, 136usize as *const u8) {
                let flush: unsafe extern "system" fn() = std::mem::transmute(f);
                flush();
            }
        }
    }

    unsafe fn build(items: &[Item]) -> HMENU {
        unsafe {
            let menu = CreatePopupMenu();
            for item in items {
                match item {
                    Item::Sep => {
                        AppendMenuW(menu, MF_SEPARATOR, 0, null());
                    }
                    Item::Cmd { id, label, checked, enabled } => {
                        let mut flags = MF_STRING;
                        if *checked {
                            flags |= MF_CHECKED;
                        }
                        if !*enabled {
                            flags |= MF_GRAYED;
                        }
                        let text = wide(&label.replace('&', "&&"));
                        AppendMenuW(menu, flags, *id as usize, text.as_ptr());
                    }
                    Item::Sub { label, items } => {
                        let sub = build(items);
                        let flags = if items.is_empty() { MF_POPUP | MF_GRAYED } else { MF_POPUP };
                        let text = wide(&label.replace('&', "&&"));
                        AppendMenuW(menu, flags, sub as usize, text.as_ptr());
                    }
                }
            }
            menu
        }
    }

    /// Muestra el menú en (x, y), relativo al área cliente en píxeles físicos.
    /// Devuelve el id del comando elegido.
    pub fn popup(hwnd: isize, items: &[Item], x: i32, y: i32) -> Option<u32> {
        if hwnd == 0 {
            return None;
        }
        unsafe {
            let hwnd = hwnd as HWND;
            let mut pt = POINT { x, y };
            ClientToScreen(hwnd, &mut pt);
            let menu = build(items);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                hwnd,
                null(),
            );
            DestroyMenu(menu); // también destruye los submenús
            (id > 0).then_some(id as u32)
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Item;
    pub fn enable_dark_menus() {}
    pub fn popup(_hwnd: isize, _items: &[Item], _x: i32, _y: i32) -> Option<u32> {
        None
    }
}

pub use imp::{enable_dark_menus, popup};
