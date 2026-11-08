//! Journal des IA : un fichier JSON par ligne, sans aucun secret.
//!
//! On y consigne la gestion des IA (ajout, clé enregistrée ou supprimée) et,
//! plus tard, chaque appel fait par un utilitaire (quelle IA, quel utilitaire,
//! durée, succès ou erreur). Ni les clés ni le contenu des requêtes ne sont
//! jamais écrits ici.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Au-delà de cette taille, le journal passe dans `ai.1.jsonl` (un seul fichier d'archive).
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LogEntry {
    /// Heure locale, déjà formatée (`2026-11-08 15:42:10`).
    pub time: String,
    /// `info`, `warn` ou `error`.
    pub level: String,
    /// Nom de l'IA concernée (vide si aucune).
    pub ai: String,
    pub event: String,
    #[serde(default)]
    pub detail: String,
}

pub fn dir() -> PathBuf {
    crate::ai::data_dir().join("logs")
}

fn file() -> PathBuf {
    dir().join("ai.jsonl")
}

fn now() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

fn record(level: &str, ai: &str, event: &str, detail: &str) {
    let entry = LogEntry {
        time: now(),
        level: level.into(),
        ai: ai.into(),
        event: event.into(),
        detail: detail.into(),
    };
    // Un échec d'écriture du journal ne doit jamais gêner l'application.
    let _ = write_entry(&entry);
}

fn write_entry(entry: &LogEntry) -> std::io::Result<()> {
    let path = file();
    fs::create_dir_all(dir())?;
    if fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
        let _ = fs::rename(&path, dir().join("ai.1.jsonl"));
    }
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(f, "{}", serde_json::to_string(entry)?)
}

pub fn info(ai: &str, event: &str, detail: &str) {
    record("info", ai, event, detail);
}

#[allow(dead_code)]
pub fn warn(ai: &str, event: &str, detail: &str) {
    record("warn", ai, event, detail);
}

pub fn error(ai: &str, event: &str, detail: &str) {
    record("error", ai, event, detail);
}

/// Pour les futurs utilitaires : consigne un appel à une IA.
#[allow(dead_code)]
pub fn call(ai: &str, utility: &str, duration_ms: u128, outcome: Result<(), &str>) {
    let detail = match outcome {
        Ok(()) => format!("{utility}, {duration_ms} ms"),
        Err(e) => format!("{utility}, {duration_ms} ms : {e}"),
    };
    match outcome {
        Ok(()) => info(ai, "Appel réussi", &detail),
        Err(_) => error(ai, "Appel échoué", &detail),
    }
}

/// Les `n` événements les plus récents, du plus récent au plus ancien.
pub fn recent(n: usize) -> Vec<LogEntry> {
    let Ok(text) = fs::read_to_string(file()) else { return Vec::new() };
    let mut entries: Vec<LogEntry> =
        text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    entries.reverse();
    entries.truncate(n);
    entries
}

pub fn clear() {
    let _ = fs::remove_file(file());
    let _ = fs::remove_file(dir().join("ai.1.jsonl"));
}
