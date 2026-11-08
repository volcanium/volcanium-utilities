//! Où se trouve le texte sélectionné à l'écran, et peut-on le modifier ?
//!
//! On cherche, dans l'ordre : les rectangles de la sélection (UI Automation,
//! qui marche dans Word, les navigateurs, les contrôles WinUI/WPF...), la
//! position du curseur de texte (contrôles Win32 classiques), puis le pointeur
//! de la souris en dernier recours. Les coordonnées sont en pixels physiques.
//!
//! UI Automation dit aussi si l'élément qui a le focus est un champ modifiable :
//! les outils qui remplacent le texte (correcteur, reformulateur) s'en passent,
//! mais le résumeur s'en sert pour choisir entre remplacer et afficher.

use std::sync::mpsc;
use std::time::Duration;

use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextEditPattern, IUIAutomationTextPattern,
    IUIAutomationValuePattern, UIA_TextEditPatternId, UIA_TextPatternId, UIA_ValuePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
};

#[derive(Clone, Debug, Default)]
pub struct Anchor {
    /// Rectangles du texte sélectionné (un par ligne). Vide si on ne les connaît pas.
    pub rects: Vec<RECT>,
    /// Point de repli quand on n'a pas de rectangle : curseur de texte ou souris.
    pub point: POINT,
    /// La sélection est dans un champ de saisie modifiable (jamais « oui » par hasard :
    /// en cas de doute, c'est « non »).
    pub editable: bool,
    /// Ce que UI Automation a répondu, pour le Journal (aide à comprendre un faux résultat).
    pub detail: String,
}

impl Anchor {
    /// Rectangle englobant le texte, ou un petit rectangle autour du point de repli.
    pub fn bounds(&self) -> RECT {
        if self.rects.is_empty() {
            return RECT { left: self.point.x, top: self.point.y - 10, right: self.point.x + 2, bottom: self.point.y + 10 };
        }
        let mut r = self.rects[0];
        for q in &self.rects[1..] {
            r.left = r.left.min(q.left);
            r.top = r.top.min(q.top);
            r.right = r.right.max(q.right);
            r.bottom = r.bottom.max(q.bottom);
        }
        r
    }
}

/// Ce que UI Automation sait de l'élément qui a le focus.
struct Inspect {
    rects: Vec<RECT>,
    editable: bool,
    detail: String,
}

/// Localise la sélection. Ne bloque jamais plus de ~400 ms (certaines
/// applications répondent très lentement à UI Automation).
pub fn locate() -> Anchor {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(inspect());
    });
    let info = rx.recv_timeout(Duration::from_millis(400)).ok().flatten();
    let point = caret_or_cursor();
    match info {
        Some(info) => Anchor { rects: info.rects, point, editable: info.editable, detail: info.detail },
        // UI Automation n'a pas répondu à temps (les navigateurs mettent du temps à la première
        // demande) : dans le doute, ce n'est pas un champ de saisie.
        None => Anchor { rects: Vec::new(), point, editable: false, detail: "UI Automation sans réponse".into() },
    }
}

fn inspect() -> Option<Inspect> {
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = (|| -> Option<Inspect> {
            let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let element = automation.GetFocusedElement().ok()?;
            let (editable, detail) = is_editable(&element);
            Some(Inspect { editable, detail, rects: selection_rects(&element).unwrap_or_default() })
        })();
        if initialized {
            CoUninitialize();
        }
        result
    }
}

/// Champ de saisie modifiable, avec le détail de ce qu'UI Automation a répondu.
///
/// Prudent : deux signaux positifs sont exigés pour tout ce qui n'est pas un vrai champ
/// de saisie (une page web, un document), car beaucoup d'éléments non modifiables
/// exposent quand même un « modèle de valeur ». Un élément en lecture seule ne l'est
/// jamais, quoi qu'il expose d'autre.
fn is_editable(element: &IUIAutomationElement) -> (bool, String) {
    // Type de contrôle « Edit » (zone de texte) dans UI Automation.
    const EDIT: i32 = 50004;
    unsafe {
        let control = element.CurrentControlType().map(|c| c.0).unwrap_or(0);
        let enabled = element.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(true);
        // `Some(false)` modifiable, `Some(true)` lecture seule, `None` pas de modèle de valeur.
        let read_only = element
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()
            .and_then(|p| p.CurrentIsReadOnly().ok())
            .map(|b| b.as_bool());
        let text_edit = element.GetCurrentPatternAs::<IUIAutomationTextEditPattern>(UIA_TextEditPatternId).is_ok();
        let editable = enabled
            && match (control == EDIT, read_only) {
                (_, Some(true)) => false,
                (true, Some(false)) => true,
                (true, None) => text_edit,
                (false, Some(false)) => text_edit,
                (false, None) => false,
            };
        let kind = if editable { "champ modifiable" } else { "lecture seule" };
        (editable, format!("{kind} (type {control}, valeur {read_only:?}, édition {text_edit}, actif {enabled})"))
    }
}

/// Rectangles de la sélection par UI Automation.
fn selection_rects(element: &IUIAutomationElement) -> Option<Vec<RECT>> {
    unsafe {
        let pattern: IUIAutomationTextPattern = element.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let selection = pattern.GetSelection().ok()?;
        let mut rects = Vec::new();
        for i in 0..selection.Length().ok()? {
            let range = selection.GetElement(i).ok()?;
            let array = range.GetBoundingRectangles().ok()?;
            if array.is_null() {
                continue;
            }
            let lower = SafeArrayGetLBound(array, 1).ok()?;
            let upper = SafeArrayGetUBound(array, 1).ok()?;
            let count = (upper - lower + 1).max(0) as usize;
            let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
            if SafeArrayAccessData(array, &mut data).is_ok() && !data.is_null() {
                // Quatre doubles par rectangle : gauche, haut, largeur, hauteur.
                let values = std::slice::from_raw_parts(data as *const f64, count);
                for r in values.chunks_exact(4) {
                    if r[2] > 0.0 && r[3] > 0.0 {
                        rects.push(RECT {
                            left: r[0] as i32,
                            top: r[1] as i32,
                            right: (r[0] + r[2]) as i32,
                            bottom: (r[1] + r[3]) as i32,
                        });
                    }
                }
                let _ = SafeArrayUnaccessData(array);
            }
            let _ = SafeArrayDestroy(array);
        }
        if rects.is_empty() { None } else { Some(rects) }
    }
}

/// Curseur de texte de la fenêtre active, sinon pointeur de la souris.
fn caret_or_cursor() -> POINT {
    unsafe {
        let foreground = GetForegroundWindow();
        let thread = GetWindowThreadProcessId(foreground, None);
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(thread, &mut info).is_ok() && !info.hwndCaret.is_invalid() {
            let c = info.rcCaret;
            if c.right > c.left || c.bottom > c.top {
                let mut p = POINT { x: c.left, y: c.top + (c.bottom - c.top) / 2 };
                if ClientToScreen(info.hwndCaret, &mut p).as_bool() {
                    return p;
                }
            }
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        p
    }
}
