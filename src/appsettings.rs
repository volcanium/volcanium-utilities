//! Réglages de l'application elle-même : thème, lancement avec Windows.

use serde::{Deserialize, Serialize};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ,
};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, PostMessageW, WM_KEYDOWN, WM_KEYUP};

use crate::ai;

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct AppSettings {
    /// 0 thème de Windows, 1 clair, 2 sombre.
    pub theme: u8,
    /// La question du raccourci sur le bureau a déjà été posée (au premier lancement).
    pub first_run_done: bool,
}

fn path() -> std::path::PathBuf {
    ai::data_dir().join("app.json")
}

pub fn load() -> AppSettings {
    std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save(s: &AppSettings) {
    let _ = std::fs::create_dir_all(ai::data_dir());
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(path(), text);
    }
}

// Lancement avec Windows : valeur de la clé `Run` de l'utilisateur (aucun droit
// administrateur requis). Le registre fait foi, pas un fichier de réglages.

const RUN_KEY: windows::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: windows::core::PCWSTR = w!("VolcaniumUtilities");

pub fn startup_enabled() -> bool {
    if crate::package::is_packaged() {
        return crate::package::startup_task_enabled();
    }
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, RRF_RT_REG_SZ, None, None, None).0 == 0 }
}

/// Active ou désactive le lancement avec Windows (démarrage en arrière-plan).
pub fn set_startup(on: bool) {
    if crate::package::is_packaged() {
        crate::package::set_startup_task(on);
        return;
    }
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let command = format!("\"{}\" --background", exe.display());
            let wide: Vec<u16> = command.encode_utf16().chain(Some(0)).collect();
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_NAME,
                REG_SZ.0,
                Some(wide.as_ptr() as *const core::ffi::c_void),
                (wide.len() * 2) as u32,
            );
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME);
        }
    }
}

// Corbeille du bureau : Windows la masque avec une valeur DWORD par icône, dans la
// clé `HideDesktopIcons`. 1 = masquée, 0 ou absente = affichée.

const BIN_ID: windows::core::PCWSTR = w!("{645FF040-5081-101B-9F08-00AA002F954E}");
/// Deux clés : une par style de menu Démarrer (moderne et classique).
const BIN_KEYS: [windows::core::PCWSTR; 2] = [
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"),
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\ClassicStartMenu"),
];

pub fn recycle_bin_hidden() -> bool {
    let mut value: u32 = 0;
    let mut size = 4u32;
    unsafe {
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            BIN_KEYS[0],
            BIN_ID,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        );
        status.0 == 0 && value == 1
    }
}

/// Masque ou affiche la corbeille, et rafraîchit le bureau tout de suite.
pub fn set_recycle_bin_hidden(hidden: bool) {
    let value: u32 = hidden as u32;
    unsafe {
        for key in BIN_KEYS {
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key,
                BIN_ID,
                REG_DWORD.0,
                Some(&value as *const u32 as *const core::ffi::c_void),
                4,
            );
        }
        // Prévient l'explorateur, puis recharge le bureau comme le ferait la touche F5.
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        let host = crate::clock_widget::find_desktop_host();
        if host != 0 {
            if let Ok(view) = FindWindowExW(Some(HWND(host as *mut _)), None, w!("SHELLDLL_DefView"), None) {
                let _ = PostMessageW(Some(view), WM_KEYDOWN, WPARAM(0x74), LPARAM(0));
                let _ = PostMessageW(Some(view), WM_KEYUP, WPARAM(0x74), LPARAM(0));
            }
        }
    }
}
