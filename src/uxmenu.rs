//! Menus contextuels à la mode de Windows 11 (coins arrondis, fond et survol modernes)
//! qui suivent le thème clair ou sombre du système.
//!
//! Les menus natifs (`TrackPopupMenu`) prennent le style de Windows 11 tout seuls, mais
//! restent clairs en mode sombre tant que le processus ne le demande pas. Windows n'offre
//! pour cela qu'une fonction non documentée de `uxtheme.dll`, utilisée par Windows
//! lui-même et par de nombreuses applications : `SetPreferredAppMode` (ordinal 135).
//! Si elle disparaissait, on retomberait simplement sur le menu clair.

use windows::core::{w, PCSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

/// À appeler une fois au démarrage, avant de créer des menus.
pub fn init() {
    unsafe {
        let Ok(lib) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        // SetPreferredAppMode(AllowDark = 1) : les menus suivent le thème du système.
        if let Some(f) = GetProcAddress(lib, PCSTR(135 as *const u8)) {
            let set_preferred_app_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_preferred_app_mode(1);
        }
        // FlushMenuThemes : applique le changement aux menus.
        if let Some(f) = GetProcAddress(lib, PCSTR(136 as *const u8)) {
            let flush_menu_themes: unsafe extern "system" fn() = std::mem::transmute(f);
            flush_menu_themes();
        }
    }
}
