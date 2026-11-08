//! Onglet « IA » : les IA configurées et leurs clés API.
//!
//! La liste des IA (nom, type, URL) est dans `ai.json`, sans secret. Les clés
//! sont dans le Gestionnaire d'identifiants (`secrets`), jamais réaffichées.

use std::path::PathBuf;

use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Button, ComboBox, ContentDialog, PasswordBox, SelectionChangedEventHandler, TextBlock, TextBox,
};
use naui_winui3::Microsoft::UI::Xaml::{FrameworkElement, RoutedEventHandler, Visibility};
use serde::{Deserialize, Serialize};
use windows_core::{Interface, Result, HSTRING};

use crate::{ailog, secrets, xaml};

/// Un type d'IA que l'on peut ajouter.
pub struct Kind {
    pub id: &'static str,
    pub name: &'static str,
    /// Page où l'on crée une clé chez le fournisseur.
    pub console: &'static str,
    pub placeholder: &'static str,
    /// L'URL de l'API est à renseigner (IA compatible OpenAI hébergée ailleurs).
    pub needs_url: bool,
    pub needs_key: bool,
    /// Modèle utilisé quand aucun n'est précisé (vide : le modèle est obligatoire).
    pub default_model: &'static str,
    /// URL de base de l'API (compatible OpenAI) ; vide pour Claude et Gemini, qui ont leur propre format.
    pub base: &'static str,
}

pub const KINDS: [Kind; 6] = [
    Kind { id: "gemini", name: "Gemini (Google)", console: "aistudio.google.com/apikey", placeholder: "AIza…", needs_url: false, needs_key: true, default_model: "gemini-2.5-flash", base: "" },
    Kind { id: "claude", name: "Claude (Anthropic)", console: "console.anthropic.com/settings/keys", placeholder: "sk-ant-…", needs_url: false, needs_key: true, default_model: "claude-haiku-5-5", base: "" },
    Kind { id: "mistral", name: "Mistral AI", console: "console.mistral.ai/api-keys", placeholder: "Clé API Mistral", needs_url: false, needs_key: true, default_model: "mistral-small-latest", base: "https://api.mistral.ai/v1" },
    Kind { id: "grok", name: "Grok (xAI)", console: "console.x.ai", placeholder: "xai-…", needs_url: false, needs_key: true, default_model: "grok-3-mini", base: "https://api.x.ai/v1" },
    Kind { id: "chatgpt", name: "ChatGPT (OpenAI)", console: "platform.openai.com/api-keys", placeholder: "sk-…", needs_url: false, needs_key: true, default_model: "gpt-5-mini", base: "https://api.openai.com/v1" },
    Kind { id: "custom", name: "Autre, compatible OpenAI", console: "", placeholder: "Clé API (facultative)", needs_url: true, needs_key: false, default_model: "", base: "" },
];

pub fn kind(id: &str) -> &'static Kind {
    KINDS.iter().find(|k| k.id == id).unwrap_or(&KINDS[KINDS.len() - 1])
}

/// Une IA configurée.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    /// Identifiant stable, aussi utilisé comme nom de la clé dans le Gestionnaire d'identifiants.
    pub id: String,
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub base_url: String,
    /// Modèle choisi ; vide pour utiliser celui par défaut du type d'IA.
    #[serde(default)]
    pub model: String,
}

impl Entry {
    pub fn effective_model(&self) -> String {
        if self.model.trim().is_empty() { kind(&self.kind).default_model.to_string() } else { self.model.trim().to_string() }
    }

    /// URL de base de l'API (formats compatibles OpenAI).
    pub fn api_base(&self) -> String {
        let k = kind(&self.kind);
        if k.needs_url { self.base_url.trim_end_matches('/').to_string() } else { k.base.to_string() }
    }
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Volcanium").join("Utilities")
}

fn config_path() -> PathBuf {
    data_dir().join("ai.json")
}

/// Charge les IA configurées. Au premier lancement, reprend les clés déjà
/// enregistrées par la première version de l'onglet (une par type d'IA).
pub fn load() -> Vec<Entry> {
    if let Ok(text) = std::fs::read_to_string(config_path()) {
        return serde_json::from_str(&text).unwrap_or_default();
    }
    let imported: Vec<Entry> = KINDS
        .iter()
        .filter(|k| secrets::get(k.id).is_some())
        .map(|k| Entry { id: k.id.into(), kind: k.id.into(), name: k.name.into(), base_url: String::new(), model: String::new() })
        .collect();
    if !imported.is_empty() {
        let _ = save(&imported);
    }
    imported
}

fn save(entries: &[Entry]) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir())?;
    std::fs::write(config_path(), serde_json::to_string_pretty(entries)?)
}

fn status_text(entry_id: &str) -> String {
    match secrets::get(entry_id) {
        Some(key) => format!("Clé enregistrée ({})", secrets::hint(&key)),
        None => "Aucune clé".to_string(),
    }
}

/// Construit la page et branche les boutons.
pub fn page() -> Result<FrameworkElement> {
    let entries = load();
    let cards: Vec<xaml::AiCard> = entries
        .iter()
        .map(|e| {
            let k = kind(&e.kind);
            xaml::AiCard {
                name: e.name.clone(),
                kind: k.name.to_string(),
                extra: if k.needs_url { format!("{} (modèle : {})", e.base_url, e.effective_model()) } else { format!("Modèle : {}  ·  clé : {}", e.effective_model(), k.console) },
                status: status_text(&e.id),
                has_key: secrets::get(&e.id).is_some(),
                placeholder: k.placeholder.to_string(),
            }
        })
        .collect();
    let page: FrameworkElement = crate::load(&xaml::ai_page(&cards))?;

    let add: Button = find(&page, "ai_add")?;
    let add_for_dialog = add.clone();
    add.Click(&RoutedEventHandler::new(move |_, _| open_add_dialog(&add_for_dialog)))?;

    for (i, entry) in entries.iter().enumerate() {
        let key: PasswordBox = find(&page, &xaml::ai_name("key", i))?;
        let status: TextBlock = find(&page, &xaml::ai_name("status", i))?;
        let save_btn: Button = find(&page, &xaml::ai_name("save", i))?;
        let delete_btn: Button = find(&page, &xaml::ai_name("delete", i))?;

        {
            let (entry, key, status) = (entry.clone(), key.clone(), status.clone());
            save_btn.Click(&RoutedEventHandler::new(move |_, _| {
                let value = key.Password()?.to_string();
                let value = value.trim();
                if value.is_empty() {
                    return Ok(());
                }
                match secrets::set(&entry.id, value) {
                    Ok(()) => {
                        key.SetPassword(&HSTRING::new())?;
                        status.SetText(&HSTRING::from(status_text(&entry.id)))?;
                        ailog::info(&entry.name, "Clé enregistrée", "");
                    }
                    Err(e) => {
                        status.SetText(&HSTRING::from("Échec de l'enregistrement"))?;
                        ailog::error(&entry.name, "Échec de l'enregistrement de la clé", &e.message());
                    }
                }
                Ok(())
            }))?;
        }

        let entry = entry.clone();
        delete_btn.Click(&RoutedEventHandler::new(move |_, _| {
            if let Err(e) = secrets::delete(&entry.id) {
                ailog::error(&entry.name, "Échec de la suppression de la clé", &e.message());
            }
            let remaining: Vec<Entry> = load().into_iter().filter(|e| e.id != entry.id).collect();
            if save(&remaining).is_ok() {
                ailog::info(&entry.name, "IA supprimée", "");
            }
            crate::show_page("ai")
        }))?;
    }
    Ok(page)
}

/// Modale « Ajouter une IA » : choix du type, nom, URL éventuelle et clé.
fn open_add_dialog(from: &Button) -> Result<()> {
    let dialog: ContentDialog = crate::load(&xaml::add_dialog())?;
    dialog.SetXamlRoot(&from.XamlRoot()?)?;
    crate::match_theme(&dialog)?;
    let root = dialog.cast::<FrameworkElement>()?;

    let kind_box: ComboBox = find(&root, "dlg_kind")?;
    let name_box: TextBox = find(&root, "dlg_name")?;
    let url_box: TextBox = find(&root, "dlg_url")?;
    let model_box: TextBox = find(&root, "dlg_model")?;
    let key_box: PasswordBox = find(&root, "dlg_key")?;
    let error: TextBlock = find(&root, "dlg_error")?;
    let add: Button = find(&root, "dlg_add")?;
    let cancel: Button = find(&root, "dlg_cancel")?;
    {
        let dialog = dialog.clone();
        cancel.Click(&RoutedEventHandler::new(move |_, _| dialog.Hide()))?;
    }

    // Le type choisi adapte les champs : indication de clé, URL pour les IA personnalisées.
    let adapt = {
        let (kind_box, name_box, url_box, key_box, model_box) =
            (kind_box.clone(), name_box.clone(), url_box.clone(), key_box.clone(), model_box.clone());
        move || -> Result<()> {
            let k = &KINDS[(kind_box.SelectedIndex()?.max(0) as usize).min(KINDS.len() - 1)];
            name_box.SetPlaceholderText(&HSTRING::from(k.name))?;
            key_box.SetPlaceholderText(&HSTRING::from(k.placeholder))?;
            model_box.SetPlaceholderText(&HSTRING::from(if k.default_model.is_empty() { "Nom du modèle (obligatoire)" } else { k.default_model }))?;
            url_box.SetVisibility(if k.needs_url { Visibility::Visible } else { Visibility::Collapsed })
        }
    };
    adapt()?;
    kind_box.SelectionChanged(&SelectionChangedEventHandler::new(move |_, _| adapt()))?;

    let dialog_for_close = dialog.clone();
    add.Click(&RoutedEventHandler::new(move |_, _| {
        let k = &KINDS[(kind_box.SelectedIndex()?.max(0) as usize).min(KINDS.len() - 1)];
        let mut name = name_box.Text()?.to_string().trim().to_string();
        let url = url_box.Text()?.to_string().trim().to_string();
        let key = key_box.Password()?.to_string().trim().to_string();
        let model = model_box.Text()?.to_string().trim().to_string();
        if name.is_empty() {
            name = k.name.to_string();
        }

        let problem = if k.needs_url && !(url.starts_with("https://") || url.starts_with("http://")) {
            Some("L'URL de l'API doit commencer par https:// (ou http:// pour un serveur local).")
        } else if k.needs_key && key.is_empty() {
            Some("Collez la clé API de cette IA.")
        } else if k.default_model.is_empty() && model.is_empty() {
            Some("Indiquez le nom du modèle à utiliser.")
        } else {
            None
        };
        if let Some(message) = problem {
            error.SetText(&HSTRING::from(message))?;
            return error.SetVisibility(Visibility::Visible);
        }

        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let entry = Entry {
            id: format!("{}-{ms}", k.id),
            kind: k.id.to_string(),
            name,
            base_url: if k.needs_url { url } else { String::new() },
            model,
        };
        let mut all = load();
        all.push(entry.clone());
        if let Err(e) = save(&all) {
            error.SetText(&HSTRING::from(format!("Enregistrement impossible : {e}")))?;
            return error.SetVisibility(Visibility::Visible);
        }
        if !key.is_empty() {
            if let Err(e) = secrets::set(&entry.id, &key) {
                ailog::error(&entry.name, "Échec de l'enregistrement de la clé", &e.message());
            }
        }
        ailog::info(&entry.name, "IA ajoutée", k.name);

        dialog_for_close.Hide()?;
        crate::show_page("ai")
    }))?;

    // L'opération asynchrone peut être abandonnée : la modale reste affichée jusqu'à sa fermeture.
    let _ = dialog.ShowAsync()?;
    Ok(())
}

/// Page « Journal IA » : derniers événements et actions.
pub fn log_page() -> Result<FrameworkElement> {
    let entries = ailog::recent(200);
    let page: FrameworkElement = crate::load(&xaml::log_page(&entries))?;

    let refresh: Button = find(&page, "log_refresh")?;
    refresh.Click(&RoutedEventHandler::new(|_, _| crate::show_page("ai-log")))?;

    let clear: Button = find(&page, "log_clear")?;
    clear.Click(&RoutedEventHandler::new(|_, _| {
        ailog::clear();
        crate::show_page("ai-log")
    }))?;

    let open: Button = find(&page, "log_open")?;
    open.Click(&RoutedEventHandler::new(|_, _| {
        let dir = ailog::dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
        Ok(())
    }))?;
    Ok(page)
}

fn find<T: Interface>(page: &FrameworkElement, name: &str) -> Result<T> {
    page.FindName(&HSTRING::from(name))?.cast()
}
