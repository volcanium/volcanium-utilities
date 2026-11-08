//! Application empaquetée (MSIX) ou non : identité du paquet, tâche de démarrage.
//!
//! Empaquetée, l'application a une identité Windows : le runtime Windows App SDK vient de
//! la dépendance déclarée dans le manifeste (plus d'amorçage à la main), le lancement avec
//! Windows passe par une tâche de démarrage (le registre de l'utilisateur est virtualisé
//! pour les applications empaquetées), et le raccourci du bureau vise l'identifiant de
//! l'application plutôt qu'un fichier.

use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::Win32::Storage::Packaging::Appx::{GetCurrentApplicationUserModelId, GetCurrentPackageFullName};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows_core::{HSTRING, PWSTR};

/// Identifiant de la tâche de démarrage, déclaré dans le manifeste.
const STARTUP_TASK: &str = "VolcaniumStartup";

/// `APPMODEL_ERROR_NO_PACKAGE` : le processus n'a pas d'identité de paquet.
const NO_PACKAGE: u32 = 15700;

pub fn is_packaged() -> bool {
    let mut length = 0u32;
    unsafe { GetCurrentPackageFullName(&mut length, None).0 != NO_PACKAGE }
}

/// Identifiant de l'application (`Famille!App`), seulement quand elle est empaquetée.
pub fn app_user_model_id() -> Option<String> {
    if !is_packaged() {
        return None;
    }
    unsafe {
        let mut length = 0u32;
        let _ = GetCurrentApplicationUserModelId(&mut length, None);
        let mut buffer = vec![0u16; length as usize];
        let status = GetCurrentApplicationUserModelId(&mut length, Some(PWSTR(buffer.as_mut_ptr())));
        if status.0 != 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buffer[..(length as usize).saturating_sub(1)]))
    }
}

/// Exécute `f` sur un thread à part (appartement multithread) et attend son résultat :
/// les opérations asynchrones de Windows ne doivent pas bloquer le thread de l'interface.
fn on_worker<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    std::thread::spawn(move || {
        unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
        f()
    })
    .join()
    .ok()
}

pub fn startup_task_enabled() -> bool {
    on_worker(|| -> windows_core::Result<bool> {
        let task = StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK))?.join()?;
        Ok(task.State()? == StartupTaskState::Enabled)
    })
    .and_then(Result::ok)
    .unwrap_or(false)
}

/// Active ou désactive le lancement avec Windows. Si l'utilisateur l'a désactivé dans les
/// paramètres de Windows (Applications, Démarrage), Windows refuse la réactivation.
pub fn set_startup_task(on: bool) {
    let _ = on_worker(move || -> windows_core::Result<()> {
        let task = StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK))?.join()?;
        if on {
            let _ = task.RequestEnableAsync()?.join()?;
        } else {
            task.Disable()?;
        }
        Ok(())
    });
}

/// Windows nous a lancés par la tâche de démarrage du paquet (ouverture de session) : on ne
/// doit pas ouvrir la fenêtre, seulement l'icône de la zone de notification.
pub fn launched_by_startup_task() -> bool {
    use windows::ApplicationModel::Activation::ActivationKind;
    is_packaged()
        && windows::ApplicationModel::AppInstance::GetActivatedEventArgs()
            .and_then(|args| args.Kind())
            .map(|kind| kind == ActivationKind::StartupTask)
            .unwrap_or(false)
}
