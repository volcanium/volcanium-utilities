//! Stockage des clés API dans le Gestionnaire d'identifiants de Windows.
//!
//! Les secrets sont chiffrés par Windows pour la session de l'utilisateur
//! (DPAPI) ; rien n'est écrit en clair sur le disque, ni dans un fichier de
//! configuration de l'application. Tous les utilitaires qui ont besoin d'une
//! clé passent par `get`.

use windows::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
    CRED_TYPE_GENERIC,
};
use windows_core::{Result, HRESULT, HSTRING, PCWSTR, PWSTR};

const TARGET_PREFIX: &str = "Volcanium.Utilities/ai/";
/// ERROR_NOT_FOUND : la clé n'existe pas (pas une erreur pour nous).
const NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);

fn target(provider: &str) -> HSTRING {
    HSTRING::from(format!("{TARGET_PREFIX}{provider}"))
}

/// Enregistre (ou remplace) la clé d'un fournisseur.
pub fn set(provider: &str, key: &str) -> Result<()> {
    let target = target(provider);
    let user = HSTRING::from("Volcanium Utilities");
    let blob = key.as_bytes();
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_ptr() as *mut u16),
        UserName: PWSTR(user.as_ptr() as *mut u16),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_ptr() as *mut u8,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&credential, 0) }
}

/// Lit la clé d'un fournisseur, `None` si elle n'est pas configurée.
pub fn get(provider: &str) -> Option<String> {
    let target = target(provider);
    let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
    unsafe {
        CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut credential).ok()?;
        let c = &*credential;
        let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
        let key = String::from_utf8(bytes.to_vec()).ok();
        CredFree(credential as *const _);
        key.filter(|k| !k.is_empty())
    }
}

/// Supprime la clé d'un fournisseur ; supprimer une clé absente n'est pas une erreur.
pub fn delete(provider: &str) -> Result<()> {
    let target = target(provider);
    match unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) } {
        Err(e) if e.code() == NOT_FOUND => Ok(()),
        other => other,
    }
}

/// Résumé affichable d'une clé : uniquement ses 4 derniers caractères.
pub fn hint(key: &str) -> String {
    let n = key.chars().count();
    if n >= 12 {
        let tail: String = key.chars().skip(n - 4).collect();
        format!("…{tail}")
    } else {
        "enregistrée".to_string()
    }
}
