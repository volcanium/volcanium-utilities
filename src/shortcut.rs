//! Raccourci de l'application sur le bureau.
//!
//! Installée (MSIX), l'application a déjà son entrée dans le menu Démarrer ; le raccourci
//! du bureau est facultatif et se crée à la demande de l'utilisateur (un paquet MSIX ne peut
//! pas poser de question à l'installation). Le raccourci vise l'identifiant de l'application,
//! comme le fait « Épingler au bureau » de Windows ; hors paquet, il vise l'exécutable.

use std::path::PathBuf;

use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, IShellLinkW, SHGetKnownFolderPath, SHParseDisplayName, ShellLink, KF_FLAG_DEFAULT,
};
use windows_core::{Interface, Result, HSTRING};

const NAME: &str = "Volcanium Utilities";

fn path() -> Option<PathBuf> {
    unsafe {
        let folder = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let desktop = folder.to_string().ok();
        CoTaskMemFree(Some(folder.0 as *const core::ffi::c_void));
        desktop.map(|d| PathBuf::from(d).join(format!("{NAME}.lnk")))
    }
}

pub fn exists() -> bool {
    path().is_some_and(|p| p.exists())
}

pub fn create() -> Result<()> {
    let file = path().ok_or_else(|| windows_core::Error::from(windows_core::HRESULT(-2147467259)))?;
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        if let Some(aumid) = crate::package::app_user_model_id() {
            // Application empaquetée : on vise son entrée du menu Démarrer (icône comprise).
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            SHParseDisplayName(&HSTRING::from(format!("shell:AppsFolder\\{aumid}")), None, &mut pidl, 0, None)?;
            let result = link.SetIDList(pidl);
            CoTaskMemFree(Some(pidl as *const core::ffi::c_void));
            result?;
        } else {
            let exe = std::env::current_exe().map_err(|_| windows_core::Error::from(windows_core::HRESULT(-2147467259)))?;
            link.SetPath(&HSTRING::from(exe.as_os_str()))?;
            link.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)?;
            if let Some(dir) = exe.parent() {
                link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
            }
        }
        link.SetDescription(&HSTRING::from(NAME))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(file.as_os_str()), true)
    }
}

pub fn remove() {
    if let Some(p) = path() {
        let _ = std::fs::remove_file(p);
    }
}
