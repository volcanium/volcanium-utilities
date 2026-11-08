//! Raccourci clavier global.
//!
//! WinUI possède la boucle de messages du thread d'interface, qui ne
//! distribuerait pas `WM_HOTKEY` à notre code. On crée donc une fenêtre cachée
//! (message seul) sur un thread dédié, avec sa propre boucle ; l'interface lui
//! demande d'enregistrer ou de retirer le raccourci par un message synchrone.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, SendMessageW,
    TranslateMessage, HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_HOTKEY, WNDCLASSW,
};
use windows_core::w;

/// Bits des modificateurs, identiques à ceux de `RegisterHotKey`.
pub const ALT: u32 = 1;
pub const CTRL: u32 = 2;
pub const SHIFT: u32 = 4;
pub const WIN: u32 = 8;
const NO_REPEAT: u32 = 0x4000;

const WM_SET_HOTKEY: u32 = WM_APP + 1;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hotkey {
    pub mods: u32,
    /// Code de touche virtuelle Windows.
    pub vk: u32,
}

impl Hotkey {
    pub fn label(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.mods & CTRL != 0 { parts.push("Ctrl".into()); }
        if self.mods & ALT != 0 { parts.push("Alt".into()); }
        if self.mods & SHIFT != 0 { parts.push("Maj".into()); }
        if self.mods & WIN != 0 { parts.push("Windows".into()); }
        parts.push(vk_name(self.vk));
        parts.join(" + ")
    }
}

/// Nom lisible d'une touche virtuelle.
pub fn vk_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).map(String::from).unwrap_or_default(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x20 => "Espace".into(),
        0x0D => "Entrée".into(),
        0x09 => "Tab".into(),
        0x08 => "Retour arrière".into(),
        0x2E => "Suppr".into(),
        0x2D => "Inser".into(),
        0x24 => "Début".into(),
        0x23 => "Fin".into(),
        0x21 => "Page haut".into(),
        0x22 => "Page bas".into(),
        0x25 => "Gauche".into(),
        0x26 => "Haut".into(),
        0x27 => "Droite".into(),
        0x28 => "Bas".into(),
        0x60..=0x69 => format!("Pavé {}", vk - 0x60),
        _ => format!("Touche 0x{vk:02X}"),
    }
}

/// Touche seule de modificateur : jamais valable comme touche principale.
pub fn is_modifier_vk(vk: u32) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Démarre le thread du raccourci. `on_pressed` est appelé sur un thread à part.
pub fn start(on_pressed: fn(i32)) {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = w!("VolcaniumUtilitiesHotkeyWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: module.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0), class, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0,
            Some(HWND_MESSAGE), None, Some(module.into()), None,
        ) else {
            return;
        };
        CALLBACK.store(on_pressed as usize, Ordering::SeqCst);
        WINDOW.store(hwnd.0 as isize, Ordering::SeqCst);
        let _ = tx.send(());

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    let _ = rx.recv();
}

static CALLBACK: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            let f = CALLBACK.load(Ordering::SeqCst);
            if f != 0 {
                // SAFETY: la valeur stockée est un `fn()` passé à `start`.
                let f: fn(i32) = unsafe { std::mem::transmute(f) };
                let id = wparam.0 as i32;
                std::thread::spawn(move || f(id));
            }
            LRESULT(0)
        }
        WM_SET_HOTKEY => {
            // wparam : modificateurs (16 bits bas) et identifiant du raccourci (au-dessus).
            let id = (wparam.0 >> 16) as i32;
            unsafe { let _ = UnregisterHotKey(Some(hwnd), id); }
            let mods = (wparam.0 & 0xFFFF) as u32;
            if mods == 0 {
                return LRESULT(1);
            }
            let ok = unsafe {
                RegisterHotKey(Some(hwnd), id, HOT_KEY_MODIFIERS(mods | NO_REPEAT), lparam.0 as u32).is_ok()
            };
            LRESULT(ok as isize)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Enregistre le raccourci (ou le retire avec `None`). Échoue si Windows le
/// refuse, typiquement parce qu'une autre application l'utilise déjà.
pub fn register(id: i32, hotkey: Option<Hotkey>) -> Result<(), String> {
    let hwnd = WINDOW.load(Ordering::SeqCst);
    if hwnd == 0 {
        return Err("Le service de raccourci n'est pas démarré.".into());
    }
    let (mods, vk) = hotkey.map_or((0, 0), |h| (h.mods, h.vk));
    let result = unsafe {
        SendMessageW(HWND(hwnd as *mut _), WM_SET_HOTKEY, Some(WPARAM(mods as usize | ((id as usize) << 16))), Some(LPARAM(vk as isize)))
    };
    if result.0 == 1 {
        Ok(())
    } else {
        Err("Windows a refusé ce raccourci : une autre application l'utilise sans doute déjà.".into())
    }
}
