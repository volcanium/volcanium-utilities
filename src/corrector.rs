//! Outils de texte pilotés par un raccourci global : le correcteur et le
//! reformulateur. Ils partagent tout le mécanisme (sélection, appel de l'IA,
//! surcouche animée, réécriture) et ne diffèrent que par leur consigne, leurs
//! libellés et leurs réglages (`Tool`).
//!
//! Principe : on simule Ctrl+C pour récupérer la sélection via le presse-papiers,
//! on appelle l'IA, puis on remplace le texte (frappe progressive, ou Ctrl+V
//! pour les textes qui s'y prêtent mal), en restaurant le presse-papiers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Button, ComboBox, ContentDialog, SelectionChangedEventHandler, TextBlock, TextBox, ToggleSwitch,
};
use naui_winui3::Microsoft::UI::Xaml::Input::KeyEventHandler;
use naui_winui3::Microsoft::UI::Xaml::{FrameworkElement, RoutedEventHandler, Visibility};
use serde::{Deserialize, Serialize};
use windows_core::{Interface, Result, HSTRING};

use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::hotkey::{self, Hotkey};
use crate::{ai, ailog, anchor, llm, overlay, secrets, xaml};

const MAX_CHARS: usize = 20_000;

// ------------------------------------------------------------------- outils

/// Ce que fait un outil : détermine la consigne envoyée à l'IA.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Correct,
    Reformulate,
    Summarize,
}

/// Description d'un outil de texte.
pub struct Tool {
    /// Position dans `TOOLS` ; l'identifiant de raccourci est `index + 1`.
    pub index: usize,
    /// Nom du fichier de réglages (`<file>.json`).
    pub file: &'static str,
    /// Étiquette de navigation de la page.
    pub page: &'static str,
    pub name: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub enable_title: &'static str,
    /// Libellés de la surcouche.
    pub busy_label: &'static str,
    pub done_label: &'static str,
    pub unchanged_label: &'static str,
    pub fail_event: &'static str,
    pub default_hotkey: Hotkey,
    /// Tons proposés : (libellé, instruction). Vide : pas de choix de ton.
    pub tones: &'static [(&'static str, &'static str)],
    pub kind: Kind,
    /// Titre de la liste d'options (« Ton », « Longueur »).
    pub option_title: &'static str,
    /// Hors d'un champ de saisie, le résultat s'affiche dans la bulle au lieu de remplacer le texte.
    pub bubble_result: bool,
}

pub static TOOLS: [Tool; 3] = [
    Tool {
        index: 0,
        file: "corrector",
        page: "corrector",
        name: "Correcteur",
        title: "Correcteur",
        subtitle: "Corrige le texte sélectionné, dans n'importe quelle application. Le texte est envoyé à l'IA choisie.",
        enable_title: "Correcteur",
        busy_label: "Correction en cours…",
        done_label: "Texte corrigé",
        unchanged_label: "Aucune faute trouvée",
        fail_event: "Correction impossible",
        default_hotkey: Hotkey { mods: hotkey::CTRL | hotkey::ALT, vk: 0x4B }, // Ctrl + Alt + K
        tones: &[],
        kind: Kind::Correct,
        option_title: "",
        bubble_result: false,
    },
    Tool {
        index: 1,
        file: "reformulator",
        page: "reformulator",
        name: "Reformulateur",
        title: "Reformulateur",
        subtitle: "Reformule le texte sélectionné, dans n'importe quelle application. Le texte est envoyé à l'IA choisie.",
        enable_title: "Reformulateur",
        busy_label: "Reformulation en cours…",
        done_label: "Texte reformulé",
        unchanged_label: "Texte inchangé",
        fail_event: "Reformulation impossible",
        default_hotkey: Hotkey { mods: hotkey::CTRL | hotkey::ALT, vk: 0x52 }, // Ctrl + Alt + R
        tones: &[
            ("Neutre", "Garde un ton neutre et naturel."),
            ("Professionnel", "Adopte un ton professionnel, courtois, clair et sobre."),
            ("Amical", "Adopte un ton chaleureux et décontracté, sans familiarité excessive."),
            ("Concis", "Rends le texte plus court et plus direct, sans perdre d'information essentielle."),
            ("Soutenu", "Adopte un registre soutenu et élégant."),
        ],
        kind: Kind::Reformulate,
        option_title: "Ton",
        bubble_result: false,
    },
    Tool {
        index: 2,
        file: "summarizer",
        page: "summarizer",
        name: "Résumeur",
        title: "Résumeur",
        subtitle: "Résume le texte sélectionné, dans n'importe quelle application : dans un champ de saisie il est remplacé, ailleurs le résumé s'affiche dans une bulle. Le texte est envoyé à l'IA choisie.",
        enable_title: "Résumeur",
        busy_label: "Résumé en cours…",
        done_label: "Texte résumé",
        unchanged_label: "Texte inchangé",
        fail_event: "Résumé impossible",
        default_hotkey: Hotkey { mods: hotkey::CTRL | hotkey::ALT, vk: 0x53 }, // Ctrl + Alt + S
        tones: &[
            ("Court", "Résume en une ou deux phrases."),
            ("Moyen", "Résume en un court paragraphe de trois à cinq phrases."),
            ("Détaillé", "Résume en un paragraphe détaillé ou en quelques points clés, sans perdre d'information importante."),
        ],
        kind: Kind::Summarize,
        option_title: "Longueur",
        bubble_result: true,
    },
];

/// Consigne envoyée à l'IA pour cet outil et ces réglages.
fn system_prompt(t: &Tool, tone: usize) -> String {
    let option = t.tones.get(tone).or(t.tones.first()).map_or("", |o| o.1);
    match t.kind {
        Kind::Correct => llm::CORRECTOR_SYSTEM.to_string(),
        Kind::Reformulate => llm::reformulator_system(option),
        Kind::Summarize => llm::summarizer_system(option),
    }
}

// ---------------------------------------------------------------- réglages

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Settings {
    pub enabled: bool,
    /// Identifiant de l'IA choisie (voir `ai::Entry::id`).
    pub ai_id: String,
    pub hotkey: Hotkey,
    /// Réécriture animée (frappe progressive) ; sinon collage instantané.
    #[serde(default = "yes")]
    pub animate: bool,
    /// Indice du ton choisi (outils qui en proposent).
    #[serde(default)]
    pub tone: usize,
}

fn yes() -> bool {
    true
}

fn default_settings(t: &Tool) -> Settings {
    Settings { enabled: false, ai_id: String::new(), hotkey: t.default_hotkey, animate: true, tone: 0 }
}

fn settings_path(t: &Tool) -> std::path::PathBuf {
    ai::data_dir().join(format!("{}.json", t.file))
}

pub fn load_settings(t: &Tool) -> Settings {
    std::fs::read_to_string(settings_path(t))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| default_settings(t))
}

fn save_settings(t: &Tool, s: &Settings) {
    let _ = std::fs::create_dir_all(ai::data_dir());
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(settings_path(t), text);
    }
}

/// Dernière erreur d'enregistrement du raccourci de chaque outil, affichée sur sa page.
static LAST_ERROR: [Mutex<Option<String>>; 3] = [Mutex::new(None), Mutex::new(None), Mutex::new(None)];

/// Démarre le service de raccourcis et applique les réglages enregistrés.
pub fn init() {
    hotkey::start(on_hotkey);
    for t in &TOOLS {
        let _ = apply(t);
    }
}

fn on_hotkey(id: i32) {
    if let Some(t) = usize::try_from(id - 1).ok().and_then(|i| TOOLS.get(i)) {
        run(t);
    }
}

/// Enregistre ou retire le raccourci d'un outil selon ses réglages.
pub fn apply(t: &'static Tool) -> std::result::Result<(), String> {
    let s = load_settings(t);
    let active = s.enabled && ai::load().iter().any(|e| e.id == s.ai_id);
    let result = hotkey::register(t.index as i32 + 1, if active { Some(s.hotkey) } else { None });
    if let Err(message) = &result {
        ailog::error("", &format!("Raccourci du {} non enregistré", t.name.to_lowercase()), message);
    }
    *LAST_ERROR[t.index].lock().unwrap_or_else(|e| e.into_inner()) = result.clone().err();
    result
}

// ------------------------------------------------------------ traitement

/// Une seule opération à la fois, tous outils confondus.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Appelée à chaque pression d'un raccourci (sur un thread dédié).
fn run(t: &'static Tool) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Err(message) = process(t) {
        ailog::error("", t.fail_event, &message);
        overlay::failure(&message);
    }
    BUSY.store(false, Ordering::SeqCst);
}

/// Le texte peut-il être « tapé » sans risque ? Une seule ligne, sans caractère
/// de contrôle : les retours à la ligne déclenchent des mises en forme
/// automatiques (listes, indentation) dans certains éditeurs.
fn can_type(text: &str) -> bool {
    text.chars().count() <= 800 && !text.chars().any(|c| c.is_control())
}

fn process(t: &'static Tool) -> std::result::Result<(), String> {
    let s = load_settings(t);
    if !s.enabled {
        return Ok(());
    }

    // On repère la sélection avant tout, tant que rien n'a bougé.
    let anchor = anchor::locate();
    let window = unsafe { GetForegroundWindow() };
    let editable = anchor.editable;
    let result_anchor = anchor.clone();
    if t.bubble_result {
        // Aide à comprendre une détection de champ qui se trompe : le détail va au Journal.
        ailog::info("", &format!("{} : sélection", t.name), &anchor.detail);
    }

    let config = ai::load()
        .into_iter()
        .find(|e| e.id == s.ai_id)
        .ok_or_else(|| "L'IA choisie n'existe plus : choisissez-en une autre dans la page de l'outil.".to_string())
        .and_then(|entry| {
            let key = secrets::get(&entry.id).unwrap_or_default();
            if key.is_empty() && ai::kind(&entry.kind).needs_key {
                Err(format!("Aucune clé API enregistrée pour « {} ».", entry.name))
            } else {
                Ok((entry, key))
            }
        });
    let (entry, key) = match config {
        Ok(config) => config,
        Err(message) => {
            overlay::show(anchor, t.busy_label);
            return Err(message);
        }
    };

    // Ton : fixé dans les réglages, ou demandé à chaque fois dans la bulle.
    let ask = !t.tones.is_empty() && s.tone >= t.tones.len();
    let tone = if ask {
        let labels: Vec<&str> = t.tones.iter().map(|(label, _)| *label).collect();
        match overlay::choose(anchor, t.busy_label, &labels) {
            Some(index) => index,
            None => return Ok(()), // annulé : on s'efface sans rien dire
        }
    } else {
        overlay::show(anchor, t.busy_label);
        s.tone.min(t.tones.len().saturating_sub(1))
    };
    if unsafe { GetForegroundWindow() } != window {
        return Err("La fenêtre active a changé : le texte n'a pas été modifié.".into());
    }

    // Les modificateurs du raccourci sont encore enfoncés : on attend qu'ils
    // soient relâchés pour que Ctrl+C simulé ne se mélange pas à Alt ou Maj.
    clip::wait_modifiers_released();

    let original = clip::get_text();
    let restore = || {
        if let Some(text) = &original {
            let _ = clip::set_text(text);
        }
    };
    let before = clip::sequence();
    clip::send_ctrl(0x43); // Ctrl+C
    let Some(selected) = clip::wait_for_copy(before) else {
        restore();
        return Err("Aucun texte sélectionné.".into());
    };
    // Le presse-papiers n'est plus utile pour l'instant : on le rend tout de suite.
    restore();
    if selected.chars().count() > MAX_CHARS {
        return Err(format!("Texte trop long (maximum {MAX_CHARS} caractères)."));
    }

    let started = Instant::now();
    let answer = llm::transform(&entry, &key, &system_prompt(t, tone), &selected);
    let elapsed = started.elapsed().as_millis();
    let transformed = match answer {
        Ok(text) => {
            ailog::call(&entry.name, t.name, elapsed, Ok(()));
            text
        }
        Err(message) => {
            ailog::call(&entry.name, t.name, elapsed, Err(&message));
            return Err(message);
        }
    };

    // Hors d'un champ de saisie, rien à remplacer : le résultat s'affiche dans la bulle.
    if t.bubble_result && !editable {
        overlay::show_result(result_anchor, &transformed);
        return Ok(());
    }

    if transformed == selected {
        overlay::success(t.unchanged_label);
        return Ok(());
    }

    if unsafe { GetForegroundWindow() } != window {
        return Err("La fenêtre active a changé : le texte n'a pas été modifié.".into());
    }
    overlay::writing();

    if s.animate && can_type(&transformed) {
        // Le voile se retire de gauche à droite pendant que l'ancien texte est supprimé,
        // puis le nouveau texte s'écrit au fil de l'eau.
        std::thread::sleep(Duration::from_millis(140));
        clip::send_key(0x2E); // Suppr : exact, quelle que soit la longueur de la sélection
        std::thread::sleep(Duration::from_millis(160));
        if let Err(message) = type_animated(&transformed, window) {
            // Le nouveau texte reste récupérable.
            let _ = clip::set_text(&transformed);
            return Err(message);
        }
    } else {
        std::thread::sleep(Duration::from_millis(260));
        clip::set_text(&transformed)?;
        clip::send_ctrl(0x56); // Ctrl+V
        std::thread::sleep(Duration::from_millis(350));
        restore();
    }
    overlay::success(t.done_label);
    Ok(())
}

/// Écrit `text` par petits paquets, sur ~16 ms par image, en un temps total
/// proportionnel à la longueur (entre 0,4 s et 1,5 s). Abandonne si l'on
/// change de fenêtre en cours de route.
fn type_animated(text: &str, window: windows::Win32::Foundation::HWND) -> std::result::Result<(), String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let total_ms = (units.len() as u64 * 14).clamp(400, 1500);
    let ticks = (total_ms / 16).max(1) as usize;
    let per_tick = units.len().div_ceil(ticks).max(1);
    let start = Instant::now();
    let mut index = 0;
    let mut tick = 0u64;
    while index < units.len() {
        if unsafe { GetForegroundWindow() } != window {
            return Err("La fenêtre active a changé pendant la réécriture : le nouveau texte est dans le presse-papiers.".into());
        }
        // Ne coupe jamais une paire de substitution (emoji).
        let mut end = (index + per_tick).min(units.len());
        if end < units.len() && (0xD800..0xDC00).contains(&units[end - 1]) {
            end += 1;
        }
        clip::type_units(&units[index..end]);
        index = end;
        tick += 1;
        let due = start + Duration::from_millis(tick * 16);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }
    Ok(())
}

/// Presse-papiers et frappes simulées.
pub(crate) mod clip {
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
        SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY,
    };

    const CF_UNICODETEXT: u32 = 13;

    pub fn sequence() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    fn open() -> bool {
        for _ in 0..15 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    pub fn get_text() -> Option<String> {
        if !open() {
            return None;
        }
        let text = unsafe {
            let result = (|| {
                let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
                let global = HGLOBAL(handle.0);
                let ptr = GlobalLock(global) as *const u16;
                if ptr.is_null() {
                    return None;
                }
                let mut len = 0;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                let _ = GlobalUnlock(global);
                Some(text)
            })();
            let _ = CloseClipboard();
            result
        };
        text.filter(|t| !t.is_empty())
    }

    pub fn set_text(text: &str) -> Result<(), String> {
        if !open() {
            return Err("Presse-papiers indisponible.".into());
        }
        let result = unsafe {
            (|| -> Result<(), String> {
                let _ = EmptyClipboard();
                let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
                let global = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).map_err(|e| e.message())?;
                let ptr = GlobalLock(global) as *mut u16;
                if ptr.is_null() {
                    return Err("Mémoire indisponible.".into());
                }
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                let _ = GlobalUnlock(global);
                SetClipboardData(CF_UNICODETEXT, Some(HANDLE(global.0))).map_err(|e| e.message())?;
                Ok(())
            })()
        };
        unsafe { let _ = CloseClipboard(); }
        result
    }

    /// Attend que Ctrl+C ait rempli le presse-papiers, puis lit le texte.
    pub fn wait_for_copy(before: u32) -> Option<String> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(900) {
            if sequence() != before {
                std::thread::sleep(Duration::from_millis(40));
                return get_text().filter(|t| !t.trim().is_empty());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }

    fn key(vk: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    /// Simule Ctrl + `vk`.
    pub fn send_ctrl(vk: u16) {
        let inputs = [key(0x11, false), key(vk, false), key(vk, true), key(0x11, true)];
        unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    }

    /// Appui et relâchement d'une touche.
    pub fn send_key(vk: u16) {
        let inputs = [key(vk, false), key(vk, true)];
        unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    }

    /// Tape des unités UTF-16 comme du texte (sans dépendre de la disposition du clavier).
    pub fn type_units(units: &[u16]) {
        let mut inputs: Vec<INPUT> = Vec::with_capacity(units.len() * 2);
        for &u in units {
            for up in [false, true] {
                inputs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(0),
                            wScan: u,
                            dwFlags: if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE },
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                });
            }
        }
        unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    }

    pub fn wait_modifiers_released() {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1500) {
            let down = [0x10, 0x11, 0x12, 0x5B, 0x5C].iter().any(|&vk| unsafe { GetAsyncKeyState(vk) } < 0);
            if !down {
                return;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}

// ------------------------------------------------------------ interface

/// Vrai pendant que le code modifie lui-même l'interrupteur (pas d'action utilisateur).
static PROGRAMMATIC: AtomicBool = AtomicBool::new(false);

pub fn page(t: &'static Tool) -> Result<FrameworkElement> {
    let s = load_settings(t);
    let entries = ai::load();
    let ai_name = entries.iter().find(|e| e.id == s.ai_id).map(|e| e.name.clone());
    let warning = if s.enabled && ai_name.is_none() {
        Some("L'IA choisie n'existe plus : choisissez-en une autre.".to_string())
    } else {
        LAST_ERROR[t.index].lock().unwrap_or_else(|e| e.into_inner()).clone()
    };
    let view = xaml::ToolView {
        title: t.title.into(),
        option_title: t.option_title.into(),
        subtitle: t.subtitle.into(),
        enable_title: t.enable_title.into(),
        enabled: s.enabled && ai_name.is_some(),
        ai_name,
        hotkey: s.hotkey.label(),
        animate: s.animate,
        warning,
        // Les tons, puis l'option qui les demande à chaque fois (dernier indice).
        tones: if t.tones.is_empty() {
            Vec::new()
        } else {
            t.tones.iter().map(|(label, _)| label.to_string()).chain(["Demander à chaque fois".to_string()]).collect()
        },
        tone: s.tone.min(t.tones.len()),
    };
    let page: FrameworkElement = crate::load(&xaml::tool_page(&view))?;

    let toggle: ToggleSwitch = find(&page, "cor_toggle")?;
    toggle.Toggled(&RoutedEventHandler::new(move |sender, _| {
        if PROGRAMMATIC.load(Ordering::SeqCst) {
            return Ok(());
        }
        let Some(sender) = sender.as_ref() else { return Ok(()) };
        let toggle = sender.cast::<ToggleSwitch>()?;
        if toggle.IsOn()? {
            // L'activation n'est effective qu'une fois l'IA choisie : on remet
            // l'interrupteur sur « désactivé » en attendant la réponse.
            PROGRAMMATIC.store(true, Ordering::SeqCst);
            let _ = toggle.SetIsOn(false);
            PROGRAMMATIC.store(false, Ordering::SeqCst);
            open_choice_dialog(t, &toggle.cast::<FrameworkElement>()?, true)
        } else {
            let mut s = load_settings(t);
            s.enabled = false;
            save_settings(t, &s);
            let _ = apply(t);
            ailog::info("", &format!("{} désactivé", t.name), "");
            crate::show_page(t.page)
        }
    }))?;

    let animate: ToggleSwitch = find(&page, "cor_animate")?;
    animate.Toggled(&RoutedEventHandler::new(move |sender, _| {
        let Some(sender) = sender.as_ref() else { return Ok(()) };
        let mut s = load_settings(t);
        s.animate = sender.cast::<ToggleSwitch>()?.IsOn()?;
        save_settings(t, &s);
        Ok(())
    }))?;

    if !t.tones.is_empty() {
        let tone: ComboBox = find(&page, "cor_tone")?;
        let tone_for_handler = tone.clone();
        tone.SelectionChanged(&SelectionChangedEventHandler::new(move |_, _| {
            if let Ok(index) = usize::try_from(tone_for_handler.SelectedIndex()?) {
                let mut s = load_settings(t);
                s.tone = index;
                save_settings(t, &s);
            }
            Ok(())
        }))?;
    }

    let change_ai: Button = find(&page, "cor_ai")?;
    let change_ai_for_dialog = change_ai.clone();
    change_ai.Click(&RoutedEventHandler::new(move |_, _| {
        open_choice_dialog(t, &change_ai_for_dialog.cast::<FrameworkElement>()?, false)
    }))?;

    let change_hotkey: Button = find(&page, "cor_hotkey")?;
    let change_hotkey_for_dialog = change_hotkey.clone();
    change_hotkey.Click(&RoutedEventHandler::new(move |_, _| {
        open_hotkey_dialog(t, &change_hotkey_for_dialog.cast::<FrameworkElement>()?)
    }))?;
    Ok(page)
}

/// Modale « Quelle IA utiliser ? » : propose uniquement les IA enregistrées.
fn open_choice_dialog(t: &'static Tool, from: &FrameworkElement, enable: bool) -> Result<()> {
    let entries = ai::load();
    let names: Vec<String> =
        entries.iter().map(|e| format!("{} ({})", e.name, ai::kind(&e.kind).name)).collect();
    let current = load_settings(t).ai_id;
    let selected = entries.iter().position(|e| e.id == current).unwrap_or(0);

    let dialog: ContentDialog = crate::load(&xaml::ai_choice_dialog(&names, selected))?;
    dialog.SetXamlRoot(&from.XamlRoot()?)?;
    crate::match_theme(&dialog)?;
    let root = dialog.cast::<FrameworkElement>()?;

    let cancel: Button = find(&root, "ch_cancel")?;
    {
        let dialog = dialog.clone();
        cancel.Click(&RoutedEventHandler::new(move |_, _| dialog.Hide()))?;
    }

    if !entries.is_empty() {
        let combo: ComboBox = find(&root, "ch_ai")?;
        let ok: Button = find(&root, "ch_ok")?;
        let dialog_for_ok = dialog.clone();
        ok.Click(&RoutedEventHandler::new(move |_, _| {
            let index = combo.SelectedIndex()?;
            let Some(entry) = usize::try_from(index).ok().and_then(|i| entries.get(i)) else { return Ok(()) };
            let mut s = load_settings(t);
            s.ai_id = entry.id.clone();
            if enable {
                s.enabled = true;
            }
            save_settings(t, &s);
            let _ = apply(t);
            let event = if enable { format!("{} activé", t.name) } else { format!("IA du {} changée", t.name.to_lowercase()) };
            ailog::info(&entry.name, &event, "");
            dialog_for_ok.Hide()?;
            crate::show_page(t.page)
        }))?;
    }

    let _ = dialog.ShowAsync()?;
    Ok(())
}

/// Combinaison de modificateurs actuellement enfoncés.
fn current_mods() -> u32 {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
    let down = |vk: i32| unsafe { GetKeyState(vk) } < 0;
    let mut mods = 0;
    if down(0x11) { mods |= hotkey::CTRL; }
    if down(0x12) { mods |= hotkey::ALT; }
    if down(0x10) { mods |= hotkey::SHIFT; }
    if down(0x5B) || down(0x5C) { mods |= hotkey::WIN; }
    mods
}

/// Modale de définition du raccourci.
fn open_hotkey_dialog(t: &'static Tool, from: &FrameworkElement) -> Result<()> {
    let previous = load_settings(t).hotkey;
    let dialog: ContentDialog =
        crate::load(&xaml::hotkey_dialog(&format!("Raccourci : {}", t.name), &previous.label()))?;
    dialog.SetXamlRoot(&from.XamlRoot()?)?;
    crate::match_theme(&dialog)?;
    let root = dialog.cast::<FrameworkElement>()?;

    let hk_box: TextBox = find(&root, "hk_box")?;
    let error: TextBlock = find(&root, "hk_error")?;
    let cancel: Button = find(&root, "hk_cancel")?;
    let ok: Button = find(&root, "hk_ok")?;
    let captured: Arc<Mutex<Option<Hotkey>>> = Arc::new(Mutex::new(None));

    {
        let (hk_box_in, error, captured) = (hk_box.clone(), error.clone(), captured.clone());
        hk_box.PreviewKeyDown(&KeyEventHandler::new(move |_, args| {
            let Some(args) = args.as_ref() else { return Ok(()) };
            let vk = args.Key()?.0 as u32;
            let mods = current_mods();
            if vk == 0x1B && mods == 0 {
                return Ok(()); // Échap seul ferme la modale
            }
            args.SetHandled(true)?;
            if hotkey::is_modifier_vk(vk) {
                return Ok(()); // on attend la touche principale
            }
            if mods == 0 {
                error.SetText(&HSTRING::from("Ajoutez au moins une touche Ctrl, Alt, Maj ou Windows."))?;
                return error.SetVisibility(Visibility::Visible);
            }
            let hk = Hotkey { mods, vk };
            *captured.lock().unwrap_or_else(|e| e.into_inner()) = Some(hk);
            hk_box_in.SetText(&HSTRING::from(hk.label()))?;
            error.SetVisibility(Visibility::Collapsed)
        }))?;
    }

    {
        let dialog = dialog.clone();
        cancel.Click(&RoutedEventHandler::new(move |_, _| dialog.Hide()))?;
    }

    let dialog_for_ok = dialog.clone();
    ok.Click(&RoutedEventHandler::new(move |_, _| {
        let Some(hk) = *captured.lock().unwrap_or_else(|e| e.into_inner()) else {
            error.SetText(&HSTRING::from("Appuyez d'abord sur la combinaison souhaitée."))?;
            return error.SetVisibility(Visibility::Visible);
        };
        // Deux outils ne peuvent pas partager la même combinaison.
        if let Some(other) = TOOLS.iter().find(|o| o.index != t.index && load_settings(o).hotkey == hk) {
            error.SetText(&HSTRING::from(format!("Cette combinaison est déjà utilisée par le {}.", other.name.to_lowercase())))?;
            return error.SetVisibility(Visibility::Visible);
        }
        let mut s = load_settings(t);
        s.hotkey = hk;
        save_settings(t, &s);
        if let Err(message) = apply(t) {
            s.hotkey = previous;
            save_settings(t, &s);
            let _ = apply(t);
            error.SetText(&HSTRING::from(message))?;
            return error.SetVisibility(Visibility::Visible);
        }
        ailog::info("", &format!("Raccourci du {} modifié", t.name.to_lowercase()), &hk.label());
        dialog_for_ok.Hide()?;
        crate::show_page(t.page)
    }))?;

    let _ = dialog.ShowAsync()?;
    Ok(())
}

fn find<T: Interface>(page: &FrameworkElement, name: &str) -> Result<T> {
    page.FindName(&HSTRING::from(name))?.cast()
}
