//! Surcouche d'état du correcteur : une pastille animée (spinner, texte, coche)
//! au-dessus du texte sélectionné, et un balayage lumineux sur la sélection.
//!
//! Fenêtre « calque » Win32 dessinée avec Direct2D et DirectWrite : transparence
//! par pixel, ombre douce, anticrénelage, DPI par écran, thème clair ou sombre.
//! Elle ne prend jamais le focus (`WS_EX_NOACTIVATE`) et laisse passer la souris
//! (`WS_EX_TRANSPARENT`), pour ne pas gêner l'application où l'on écrit.
//!
//! L'état vit dans `STATE` ; le thread de la fenêtre le lit à chaque image
//! (~60 par seconde) et en déduit toutes les animations à partir des temps
//! écoulés, donc les appelants n'ont qu'à changer de phase.

use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

use windows::core::w;
use windows_numerics::{Matrix3x2, Vector2};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN,
    D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F,
    D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1BitmapBrush, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, MonitorFromPoint,
    ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW,
    KillTimer, PostMessageW, RegisterClassW, SetWindowLongPtrW, SetWindowsHookExW, UnhookWindowsHookEx,
    GWL_EXSTYLE, HHOOK, KBDLLHOOKSTRUCT, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
    SetTimer, SetWindowPos, ShowWindow, TranslateMessage, UpdateLayeredWindow, HWND_TOPMOST, MSG,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_APP, WM_TIMER,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::anchor::Anchor;

// ---------------------------------------------------------------- état partagé

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Hidden,
    /// Attente de l'IA.
    Loading,
    /// Choix d'une option (ton) par clic ou par numéro.
    Choosing,
    /// Remplacement du texte en cours.
    Writing,
    Success,
    Failure,
    /// Résultat affiché dans la bulle (résumé hors d'un champ de saisie).
    Result,
}

struct State {
    phase: Phase,
    /// Dernier changement de phase.
    phase_at: Instant,
    /// Apparition de la pastille (pour l'entrée).
    shown_at: Instant,
    /// Début de la sortie, s'il y en a une.
    exit_at: Option<Instant>,
    anchor: Anchor,
    label: String,
    prev_label: String,
    label_at: Instant,
    /// Une nouvelle mise en page est nécessaire (nouvelle apparition).
    relayout: bool,
    /// Choix proposé : options, puce choisie (avec l'instant du choix) et canal de réponse.
    options: Vec<String>,
    chosen: Option<(usize, Instant)>,
    reply: Option<mpsc::Sender<Option<usize>>>,
    /// Libellé d'attente à afficher une fois le choix fait.
    busy_label: String,
    /// Texte du résultat de la bulle, et instant de la dernière copie.
    result_text: std::sync::Arc<String>,
    copied_at: Option<Instant>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
const WM_UPDATE: u32 = WM_APP + 10;

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_mut().map(f)
}

fn notify() {
    let hwnd = WINDOW.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe { let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_UPDATE, WPARAM(0), LPARAM(0)); }
    }
}

fn set_label(s: &mut State, label: &str) {
    if s.label != label {
        s.prev_label = std::mem::replace(&mut s.label, label.to_string());
        s.label_at = Instant::now();
    }
}

/// Affiche la pastille « Correction en cours… » au-dessus de la sélection.
pub fn show(anchor: Anchor, label: &str) {
    with_state(|s| {
        let now = Instant::now();
        s.phase = Phase::Loading;
        s.phase_at = now;
        s.shown_at = now;
        s.exit_at = None;
        s.anchor = anchor;
        s.label = label.to_string();
        s.prev_label = String::new();
        s.label_at = now - Duration::from_secs(5);
        s.relayout = true;
    });
    notify();
}

/// Propose des options dans la pastille et attend le choix : un clic sur une
/// puce ou la touche du numéro correspondant (1, 2, 3...). Renvoie l'indice
/// choisi, ou `None` si l'on annule (Échap) ou si le délai expire. Une fois le
/// choix fait, la pastille passe à l'attente avec `busy_label`.
/// À appeler depuis un thread de travail, jamais depuis l'interface.
pub fn choose(anchor: Anchor, busy_label: &str, options: &[&str]) -> Option<usize> {
    let (tx, rx) = mpsc::channel();
    with_state(|s| {
        let now = Instant::now();
        s.phase = Phase::Choosing;
        s.phase_at = now;
        s.shown_at = now;
        s.exit_at = None;
        s.anchor = anchor;
        s.label = String::new();
        s.prev_label = String::new();
        s.label_at = now - Duration::from_secs(5);
        s.relayout = true;
        s.options = options.iter().map(|o| o.to_string()).collect();
        s.chosen = None;
        s.reply = Some(tx);
        s.busy_label = busy_label.to_string();
    });
    notify();
    match rx.recv_timeout(Duration::from_secs(40)) {
        Ok(choice) => choice,
        Err(_) => {
            cancel_choice();
            None
        }
    }
}

/// Annule le choix en cours : la pastille s'efface, sans message d'erreur.
fn cancel_choice() {
    with_state(|s| {
        if s.phase != Phase::Choosing {
            return;
        }
        if let Some(tx) = s.reply.take() {
            let _ = tx.send(None);
        }
        s.chosen = None;
        s.exit_at = Some(Instant::now());
    });
}

/// Valide une puce (clic ou touche) ; la réponse part après un bref accusé visuel.
fn submit(index: usize) {
    with_state(|s| {
        if s.phase == Phase::Choosing && s.chosen.is_none() && index < s.options.len() {
            s.chosen = Some((index, Instant::now()));
        }
    });
}

/// Affiche un résultat dans la bulle (la pastille s'agrandit en carte au-dessus du
/// texte) : on le copie d'un clic, on le ferme avec la croix ou Échap.
pub fn show_result(anchor: Anchor, text: &str) {
    // Aperçu raisonnable : au-delà, la carte deviendrait plus grande que l'écran.
    const MAX_SHOWN: usize = 1200;
    let mut shown: String = text.trim().chars().take(MAX_SHOWN).collect();
    if text.trim().chars().count() > MAX_SHOWN {
        shown.push('…');
    }
    with_state(|s| {
        let now = Instant::now();
        s.phase = Phase::Result;
        s.phase_at = now;
        s.shown_at = now;
        s.exit_at = None;
        s.anchor = anchor;
        s.result_text = std::sync::Arc::new(text.trim().to_string());
        s.copied_at = None;
        // Le texte affiché peut être tronqué ; la copie garde le texte complet.
        s.label = shown;
        s.relayout = true;
    });
    notify();
}

/// Ferme la bulle de résultat.
fn dismiss_result() {
    with_state(|s| {
        if s.phase == Phase::Result && s.exit_at.is_none() {
            s.exit_at = Some(Instant::now());
        }
    });
}

/// L'IA a répondu : le balayage se retire et le texte est réécrit.
pub fn writing() {
    with_state(|s| {
        s.phase = Phase::Writing;
        s.phase_at = Instant::now();
        set_label(s, "Réécriture…");
    });
    notify();
}

/// Terminé : coche, puis la pastille disparaît.
pub fn success(label: &str) {
    with_state(|s| {
        let now = Instant::now();
        s.phase = Phase::Success;
        s.phase_at = now;
        s.exit_at = Some(now + Duration::from_millis(700));
        set_label(s, label);
    });
    notify();
}

/// Échec : message court, puis la pastille disparaît.
pub fn failure(message: &str) {
    let short: String = message.chars().take(54).collect();
    with_state(|s| {
        let now = Instant::now();
        if s.phase == Phase::Hidden {
            s.shown_at = now;
            s.relayout = true;
        }
        s.phase = Phase::Failure;
        s.phase_at = now;
        s.exit_at = Some(now + Duration::from_millis(2600));
        set_label(s, &short);
    });
    notify();
}

/// Démarre le thread de la surcouche.
pub fn start() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(State {
        phase: Phase::Hidden,
        phase_at: Instant::now(),
        shown_at: Instant::now(),
        exit_at: None,
        anchor: Anchor::default(),
        label: String::new(),
        prev_label: String::new(),
        label_at: Instant::now(),
        relayout: false,
        options: Vec::new(),
        chosen: None,
        reply: None,
        busy_label: String::new(),
        result_text: Default::default(),
        copied_at: None,
    });
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = w!("VolcaniumUtilitiesOverlay");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: module.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None,
        ) else {
            return;
        };
        WINDOW.store(hwnd.0 as isize, Ordering::SeqCst);
        let _ = tx.send(());

        let mut renderer = Renderer::new(hwnd);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            match msg.message {
                WM_UPDATE => {
                    if let Some(r) = renderer.as_mut() {
                        r.on_update(hwnd);
                    }
                }
                WM_TIMER => {
                    if let Some(r) = renderer.as_mut() {
                        r.frame(hwnd);
                    }
                }
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    });
    let _ = rx.recv();
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Nombre de puces proposées tant qu'un choix est en cours (0 sinon) : le
/// crochet clavier ne fait rien quand il vaut 0.
static CHOOSING: AtomicUsize = AtomicUsize::new(0);
/// Une bulle de résultat est ouverte : Échap la ferme.
static RESULT_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Crochet clavier global actif pendant un choix : les touches 1 à 9 (rangée du
/// haut ou pavé numérique) choisissent la puce correspondante, Échap annule. Ces
/// touches ne sont pas transmises à l'application où l'on écrit.
unsafe extern "system" fn key_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let count = CHOOSING.load(Ordering::SeqCst);
        let result_open = RESULT_OPEN.load(Ordering::SeqCst);
        if count > 0 || result_open {
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let injected = info.flags.0 & 0x10 != 0; // LLKHF_INJECTED : nos propres frappes simulées
            let is_down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if !injected {
                let index = match info.vkCode {
                    0x31..=0x39 => Some((info.vkCode - 0x31) as usize),
                    0x61..=0x69 => Some((info.vkCode - 0x61) as usize),
                    _ => None,
                };
                if let Some(i) = index.filter(|&i| i < count) {
                    if is_down {
                        submit(i);
                    }
                    return LRESULT(1);
                }
                if info.vkCode == 0x1B {
                    if is_down {
                        if count > 0 {
                            cancel_choice();
                        } else {
                            dismiss_result();
                        }
                    }
                    return LRESULT(1);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

// ------------------------------------------------------------------- dessin

#[derive(Clone, Copy)]
struct Palette {
    dark: bool,
    accent: D2D1_COLOR_F,
    success: D2D1_COLOR_F,
    danger: D2D1_COLOR_F,
    surface: D2D1_COLOR_F,
    border: D2D1_COLOR_F,
    text: D2D1_COLOR_F,
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

fn with_a(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a: c.a * a, ..c }
}

fn palette() -> Palette {
    let mut light: u32 = 0;
    let mut size = 4u32;
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut light as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        );
    }
    if light != 0 {
        Palette {
            dark: false,
            accent: rgba(0xFF, 0x71, 0x4D, 1.0),
            success: rgba(0x16, 0xA3, 0x4A, 1.0),
            danger: rgba(0xDC, 0x26, 0x26, 1.0),
            surface: rgba(0xFC, 0xFC, 0xFD, 0.97),
            border: rgba(0x1C, 0x1B, 0x1A, 0.12),
            text: rgba(0x1F, 0x1F, 0x22, 0.92),
        }
    } else {
        Palette {
            dark: true,
            accent: rgba(0xFF, 0x71, 0x4D, 1.0),
            success: rgba(0x4A, 0xDE, 0x80, 1.0),
            danger: rgba(0xF8, 0x71, 0x71, 1.0),
            surface: rgba(0x26, 0x26, 0x29, 0.97),
            border: rgba(0xFF, 0xFF, 0xFF, 0.12),
            text: rgba(0xF4, 0xF4, 0xF5, 0.94),
        }
    }
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}
fn ease_in(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}
fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn ms(d: Duration) -> f32 {
    d.as_secs_f32() * 1000.0
}

struct Renderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    format: IDWriteTextFormat,
    screen: HDC,
    mem: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    /// Taille de la zone de dessin en pixels.
    size: (i32, i32),
    /// Coin supérieur gauche de la fenêtre à l'écran.
    origin: POINT,
    scale: f32,
    pal: Palette,
    timer_on: bool,
    /// Police des numéros dans les puces du choix.
    badge_format: IDWriteTextFormat,
    /// La fenêtre capte la souris et le clavier (pendant un choix).
    interactive: bool,
    hook: Option<HHOOK>,
    last_down: bool,
    /// Police du texte des cartes de résultat (avec retour à la ligne).
    body_format: IDWriteTextFormat,
    /// Taille de la carte de résultat (largeur, hauteur), quand il y en a une.
    result_card: Option<(f32, f32)>,
    /// La bulle grandit vers le haut (bas fixe) ou vers le bas (haut fixe).
    grow_up: bool,
    pill_bottom: f32,
    height_from: f32,
    height_to: f32,
    height_at: Instant,
    last_hover: Option<usize>,
    /// Rectangles des puces à la dernière image (pixels de la fenêtre).
    chips: Vec<D2D_RECT_F>,
    /// Fond flou derrière la bulle (voir `frost`), repris à chaque nouvelle mise en page.
    frost: Option<crate::frost::Frost>,
    /// Zone de dessin de la pastille et des rectangles de sélection, en pixels de la fenêtre.
    pill_left: f32,
    pill_top: f32,
    /// Largeur de la pastille : on anime d'une largeur à l'autre.
    width_from: f32,
    width_to: f32,
    width_at: Instant,
    rects: Vec<RECT>,
    selection: RECT,
}

impl Renderer {
    fn new(_hwnd: HWND) -> Option<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = d2d.CreateDCRenderTarget(&props).ok()?;
            let brush = rt.CreateSolidColorBrush(&rgba(0, 0, 0, 1.0), None).ok()?;
            let format = dwrite
                .CreateTextFormat(
                    w!("Segoe UI Variable Text"),
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    13.0,
                    w!("fr-FR"),
                )
                .ok()?;
            let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let badge_format = dwrite
                .CreateTextFormat(
                    w!("Segoe UI Variable Text"),
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    11.5,
                    w!("fr-FR"),
                )
                .ok()?;
            let _ = badge_format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = badge_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = badge_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let body_format = dwrite
                .CreateTextFormat(
                    w!("Segoe UI Variable Text"),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    13.5,
                    w!("fr-FR"),
                )
                .ok()?;
            let _ = body_format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);

            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            Some(Self {
                d2d,
                dwrite,
                rt,
                brush,
                format,
                screen,
                mem,
                bitmap: HBITMAP::default(),
                old_bitmap: HGDIOBJ::default(),
                size: (0, 0),
                origin: POINT::default(),
                scale: 1.0,
                pal: palette(),
                timer_on: false,
                badge_format,
                interactive: false,
                hook: None,
                last_down: false,
                body_format,
                result_card: None,
                grow_up: true,
                pill_bottom: 0.0,
                height_from: 0.0,
                height_to: 0.0,
                height_at: Instant::now(),
                last_hover: None,
                chips: Vec::new(),
                frost: None,
                pill_left: 0.0,
                pill_top: 0.0,
                width_from: 0.0,
                width_to: 0.0,
                width_at: Instant::now(),
                rects: Vec::new(),
                selection: RECT::default(),
            })
        }
    }

    /// Mise en page : taille et position de la fenêtre selon la sélection et l'écran.
    fn layout(&mut self, hwnd: HWND, anchor: &Anchor, result: Option<&str>) {
        unsafe {
            let sel = anchor.bounds();
            let hmon = MonitorFromPoint(POINT { x: sel.left, y: sel.top }, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(hmon, &mut mi);
            let work = mi.rcWork;
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            self.scale = dx as f32 / 96.0;
            self.pal = palette();
            let s = self.scale;

            // La pastille : au-dessus du texte, à gauche, sinon en dessous.
            let mut pill_h = 38.0 * s;
            let mut max_w = 780.0 * s;
            self.result_card = None;
            if let Some(text) = result {
                // Carte de résultat : la bulle a la taille de son texte.
                let (card_w, card_h) = self.result_size(text);
                self.result_card = Some((card_w, card_h));
                pill_h = card_h;
                max_w = card_w;
            }
            let gap = 10.0 * s;
            let margin = 30.0 * s;
            let mut left = sel.left as f32;
            left = left.min(work.right as f32 - max_w - 8.0 * s).max(work.left as f32 + 8.0 * s);
            let mut top = sel.top as f32 - gap - pill_h;
            self.grow_up = true;
            if top < work.top as f32 + 6.0 * s {
                top = sel.bottom as f32 + gap;
                self.grow_up = false;
            }
            let pill = RECT {
                left: left as i32,
                top: top as i32,
                right: (left + max_w) as i32,
                bottom: (top + pill_h) as i32,
            };

            // On ne dessine le balayage que si la sélection est connue et d'une taille raisonnable.
            let sel_w = (sel.right - sel.left) as i64;
            let sel_h = (sel.bottom - sel.top) as i64;
            let shimmer = !anchor.rects.is_empty() && sel_w * sel_h < 5_000_000;
            self.rects = if shimmer { anchor.rects.clone() } else { Vec::new() };
            self.selection = sel;

            let mut area = pill;
            if shimmer {
                area.left = area.left.min(sel.left);
                area.top = area.top.min(sel.top);
                area.right = area.right.max(sel.right);
                area.bottom = area.bottom.max(sel.bottom);
            }
            let m = margin as i32;
            let win = RECT {
                left: (area.left - m).max(work.left),
                top: (area.top - m).max(work.top),
                right: (area.right + m).min(work.right),
                bottom: (area.bottom + m).min(work.bottom),
            };
            self.origin = POINT { x: win.left, y: win.top };
            self.pill_left = pill.left as f32 - win.left as f32;
            self.pill_top = pill.top as f32 - win.top as f32;
            self.pill_bottom = pill.bottom as f32 - win.top as f32;
            let (w_px, h_px) = ((win.right - win.left).max(1), (win.bottom - win.top).max(1));
            self.resize(w_px, h_px);
            // Fond flou : ce qu'il y a derrière la bulle, à son emplacement final.
            self.frost = crate::frost::Frost::capture(
                self.screen,
                pill.left,
                pill.top,
                pill.right - pill.left,
                pill.bottom - pill.top,
                5,
            )
            .map(|f| f.at((pill.left - win.left) as f32, (pill.top - win.top) as f32));
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Taille de la carte de résultat : largeur selon le texte (bornée), hauteur selon le retour à la ligne.
    fn result_size(&self, text: &str) -> (f32, f32) {
        let s = self.scale;
        let pad = 16.0 * s;
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe {
            if let Ok(layout) = self.dwrite.CreateTextLayout(&wide, &self.body_format, 4000.0, 100.0) {
                let _ = layout.GetMetrics(&mut metrics);
            }
            let card_w = (metrics.widthIncludingTrailingWhitespace + 2.0 * pad).clamp(260.0 * s, 480.0 * s);
            let mut text_h = 20.0 * s;
            if let Ok(layout) = self.dwrite.CreateTextLayout(&wide, &self.body_format, card_w - 2.0 * pad, 10_000.0) {
                let mut m = DWRITE_TEXT_METRICS::default();
                let _ = layout.GetMetrics(&mut m);
                text_h = m.height.min(300.0 * s);
            }
            (card_w, pad + text_h + 10.0 * s + 28.0 * s + 12.0 * s)
        }
    }

    fn resize(&mut self, w: i32, h: i32) {
        if self.size == (w, h) && !self.bitmap.is_invalid() {
            return;
        }
        unsafe {
            if !self.bitmap.is_invalid() {
                SelectObject(self.mem, self.old_bitmap);
                let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            if let Ok(bitmap) = CreateDIBSection(Some(self.screen), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                self.old_bitmap = SelectObject(self.mem, HGDIOBJ(bitmap.0));
                self.bitmap = bitmap;
                self.size = (w, h);
            }
        }
    }

    fn on_update(&mut self, hwnd: HWND) {
        let snapshot = with_state(|s| {
            let relayout = s.relayout;
            s.relayout = false;
            let text = if s.phase == Phase::Result { Some(s.label.clone()) } else { None };
            (s.phase, relayout, s.anchor.clone(), text)
        });
        let Some((phase, relayout, anchor, result)) = snapshot else { return };
        if phase == Phase::Hidden {
            return;
        }
        if relayout {
            self.layout(hwnd, &anchor, result.as_deref());
            if phase != Phase::Result {
                self.width_from = 0.0;
                self.width_to = 0.0;
                self.height_from = 0.0;
                self.height_to = 0.0;
            }
            unsafe { let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
        }
        if !self.timer_on {
            unsafe { SetTimer(Some(hwnd), 1, 16, None); }
            self.timer_on = true;
        }
        self.frame(hwnd);
    }

    fn text_width(&self, text: &str) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&wide, &self.format, 2000.0, 100.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            m.widthIncludingTrailingWhitespace
        }
    }

    /// Une image d'animation.
    fn frame(&mut self, hwnd: HWND) {
        let Some((phase, phase_at, shown_at, exit_at, label, prev_label, label_at, options, chosen, result_text, copied_at)) =
            with_state(|s| {
                (
                    s.phase, s.phase_at, s.shown_at, s.exit_at, s.label.clone(), s.prev_label.clone(),
                    s.label_at, s.options.clone(), s.chosen, s.result_text.clone(), s.copied_at,
                )
            })
        else {
            return;
        };
        let now = Instant::now();

        // Choix fait : après un bref accusé, on répond et on passe à l'attente.
        if phase == Phase::Choosing {
            if let Some((index, at)) = chosen {
                if now.duration_since(at) > Duration::from_millis(170) {
                    with_state(|s| {
                        if let Some(tx) = s.reply.take() {
                            let _ = tx.send(Some(index));
                        }
                        s.phase = Phase::Loading;
                        s.phase_at = now;
                        s.options.clear();
                        s.chosen = None;
                        let busy = s.busy_label.clone();
                        set_label(s, &busy);
                    });
                    return;
                }
            }
        }
        // La fenêtre n'intercepte la souris et le clavier que pendant un choix ou un résultat affiché.
        let choosing = phase == Phase::Choosing && exit_at.is_none() && chosen.is_none();
        let result_open = phase == Phase::Result && exit_at.is_none();
        self.set_interactive(hwnd, choosing || result_open, if choosing { options.len() } else { 0 }, result_open);

        // Survol et clic sur les puces (d'après la position du pointeur).
        let mut hover = None;
        if (phase == Phase::Choosing || phase == Phase::Result) && exit_at.is_none() {
            let mut cursor = POINT::default();
            unsafe { let _ = GetCursorPos(&mut cursor); }
            let (cx, cy) = ((cursor.x - self.origin.x) as f32, (cursor.y - self.origin.y) as f32);
            hover = self.chips.iter().position(|r| cx >= r.left && cx <= r.right && cy >= r.top && cy <= r.bottom);
            let down = unsafe { GetAsyncKeyState(0x01) } < 0;
            if down && !self.last_down {
                if let Some(i) = hover {
                    if phase == Phase::Result {
                        match i {
                            0 => {
                                let _ = crate::corrector::clip::set_text(&result_text);
                                with_state(|s| s.copied_at = Some(now));
                            }
                            _ => dismiss_result(),
                        }
                    } else {
                        submit(i);
                    }
                }
            }
            self.last_down = down;
        }

        // Une carte de résultat immobile ne demande aucun redessin : on ne redessine que si le
        // survol change, pendant l'accusé de copie, ou pendant les animations d'entrée et de sortie.
        if phase == Phase::Result
            && exit_at.is_none()
            && ms(now - phase_at) > 700.0
            && copied_at.map_or(true, |c| ms(now - c) > 1700.0)
            && hover == self.last_hover
        {
            return;
        }
        self.last_hover = hover;

        // Sortie : fondu puis masquage de la fenêtre.
        let mut alpha = ease_out(ms(now - shown_at) / 200.0);
        let mut exit_p = 0.0;
        if let Some(at) = exit_at {
            if now >= at {
                exit_p = ms(now - at) / 190.0;
                if exit_p >= 1.0 {
                    with_state(|s| {
                        if s.exit_at == exit_at {
                            s.phase = Phase::Hidden;
                        }
                    });
                    self.stop(hwnd);
                    return;
                }
                alpha *= 1.0 - ease_in(exit_p);
            }
        }
        // Garde-fou : jamais plus de 3 minutes à l'écran.
        if ms(now - shown_at) > 180_000.0 {
            self.stop(hwnd);
            return;
        }

        let s = self.scale;

        // Largeur de la pastille : animée vers la largeur du libellé courant.
        let chip_widths = if phase == Phase::Choosing { self.chip_widths(&options) } else { Vec::new() };
        let target_w = if let (Phase::Result, Some((card_w, _))) = (phase, self.result_card) {
            card_w
        } else if phase == Phase::Choosing {
            16.0 * s + chip_widths.iter().sum::<f32>() + 4.0 * s * chip_widths.len().saturating_sub(1) as f32
        } else {
            (14.0 * s) * 2.0 + 18.0 * s + 10.0 * s + self.text_width(&label) * 1.0
        };
        if (target_w - self.width_to).abs() > 0.5 {
            self.width_from = if self.width_to == 0.0 { target_w } else { self.current_width(now) };
            self.width_to = target_w;
            self.width_at = now;
        }
        let pill_w = self.current_width(now);
        // Hauteur : 38 px pour la pastille, celle du texte pour la carte de résultat ; la bulle
        // s'étire de l'une à l'autre.
        let target_h = self.result_card.filter(|_| phase == Phase::Result).map_or(38.0 * s, |c| c.1);
        if (target_h - self.height_to).abs() > 0.5 {
            self.height_from = if self.height_to == 0.0 { target_h } else { self.current_height(now) };
            self.height_to = target_h;
            self.height_at = now;
        }
        let pill_h = self.current_height(now);

        // Entrée : léger décalage vers le haut et mise à l'échelle.
        let enter = ease_out(ms(now - shown_at) / 220.0);
        let rise = (1.0 - enter) * 10.0 * s - ease_in(exit_p) * 4.0 * s;
        let zoom = lerp(0.94, 1.0, enter);
        let base_y = if self.grow_up { self.pill_bottom - pill_h } else { self.pill_top };
        let (px, py) = (self.pill_left, base_y + rise);

        unsafe {
            let rt = &self.rt;
            let rect = RECT { left: 0, top: 0, right: self.size.0, bottom: self.size.1 };
            if rt.BindDC(self.mem, &rect).is_err() {
                return;
            }
            // Le pinceau du fond flou se crée sur la cible de rendu une fois liée.
            let frost_brush = self.frost.as_mut().and_then(|f| f.brush(rt));
            rt.BeginDraw();
            let _ = rt.Clear(Some(&rgba(0, 0, 0, 0.0)));

            // --- Balayage lumineux sur la sélection (attente), qui se retire à la réécriture.
            let t_phase = ms(now - phase_at);
            let shimmer_visible = match phase {
                Phase::Loading => 1.0,
                Phase::Writing => 1.0 - ease_in_out(t_phase / 260.0),
                _ => 0.0,
            };
            if shimmer_visible > 0.0 && !self.rects.is_empty() {
                self.draw_shimmer(now, shown_at, phase, t_phase, shimmer_visible, enter);
            }

            // --- Pastille.
            let center = Vector2 { X: px + pill_w / 2.0, Y: py + pill_h / 2.0 };
            let m = Matrix3x2 {
                M11: zoom, M12: 0.0, M21: 0.0, M22: zoom,
                M31: center.X - center.X * zoom, M32: center.Y - center.Y * zoom,
            };
            rt.SetTransform(&m);
            self.draw_pill(px, py, pill_w, pill_h, frost_brush.as_ref());

            if phase == Phase::Result {
                // Carte de résultat : le texte, puis les actions (copier, fermer).
                let chip = 28.0 * s;
                let pad = 16.0 * s;
                let top = py + pill_h - 12.0 * s - chip;
                let close = D2D_RECT_F { left: px + pill_w - pad - chip, top, right: px + pill_w - pad, bottom: top + chip };
                let copy = D2D_RECT_F { left: close.left - 6.0 * s - chip, top, right: close.left - 6.0 * s, bottom: top + chip };
                self.chips = vec![copy, close];
                self.draw_result(&label, px, py, pill_w, pill_h, hover, phase_at, copied_at, now);
            } else if phase == Phase::Choosing {
                // Choix : une puce par option, numérotée, cliquable.
                let chip_h = 26.0 * s;
                let chip_top = py + (pill_h - chip_h) / 2.0;
                let mut x = px + 8.0 * s;
                let mut rects = Vec::with_capacity(chip_widths.len());
                for w in &chip_widths {
                    rects.push(D2D_RECT_F { left: x, top: chip_top, right: x + w, bottom: chip_top + chip_h });
                    x += w + 4.0 * s;
                }
                self.chips = rects.clone();
                self.draw_chips(&options, &rects, phase_at, now, hover, chosen, exit_p);
            } else {
                // Icône (spinner, coche ou point d'exclamation).
                let icon_r = 8.0 * s;
                let icon_c = Vector2 { X: px + 14.0 * s + icon_r, Y: py + pill_h / 2.0 };
                self.draw_icon(icon_c, icon_r, phase, now, phase_at);

                // Libellé : fondu enchaîné entre l'ancien et le nouveau.
                let text_x = px + 14.0 * s + icon_r * 2.0 + 10.0 * s;
                let fade = ease_in_out(ms(now - label_at) / 180.0);
                if !prev_label.is_empty() && fade < 1.0 {
                    self.draw_text(&prev_label, text_x, py, pill_h, 1.0 - fade);
                }
                self.draw_text(&label, text_x, py, pill_h, if prev_label.is_empty() { 1.0 } else { fade });
            }

            rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
            let _ = rt.EndDraw(None, None);

            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0) as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let size = SIZE { cx: self.size.0, cy: self.size.1 };
            let zero = POINT { x: 0, y: 0 };
            let _ = UpdateLayeredWindow(
                hwnd,
                Some(self.screen),
                Some(&self.origin),
                Some(&size),
                Some(self.mem),
                Some(&zero),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    fn current_height(&self, now: Instant) -> f32 {
        lerp(self.height_from, self.height_to, ease_in_out(ms(now - self.height_at) / 260.0))
    }

    fn current_width(&self, now: Instant) -> f32 {
        lerp(self.width_from, self.width_to, ease_in_out(ms(now - self.width_at) / 220.0))
    }

    /// Largeur de chaque puce : numéro, libellé et marges.
    fn chip_widths(&self, options: &[String]) -> Vec<f32> {
        let s = self.scale;
        options.iter().map(|o| 6.0 * s + 18.0 * s + 6.0 * s + self.text_width(o) + 12.0 * s).collect()
    }

    /// Bascule la fenêtre entre « laisse tout passer » et « capte souris et clavier ».
    /// En mode interactif, un crochet clavier réserve les chiffres et Échap.
    fn set_interactive(&mut self, hwnd: HWND, on: bool, choices: usize, result: bool) {
        unsafe {
            if on != self.interactive {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                let transparent = WS_EX_TRANSPARENT.0 as isize;
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if on { ex & !transparent } else { ex | transparent });
                self.interactive = on;
            }
            if on && self.hook.is_none() {
                if let Ok(module) = GetModuleHandleW(None) {
                    if let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), Some(module.into()), 0) {
                        self.hook = Some(hook);
                    }
                }
            }
            RESULT_OPEN.store(result, Ordering::SeqCst);
            if on {
                CHOOSING.store(choices, Ordering::SeqCst);
            } else {
                CHOOSING.store(0, Ordering::SeqCst);
                if let Some(hook) = self.hook.take() {
                    let _ = UnhookWindowsHookEx(hook);
                }
                self.last_down = false;
            }
        }
    }

    /// Dessine les puces du choix : numéro dans un badge, libellé, survol et accusé de choix.
    unsafe fn draw_chips(
        &self,
        options: &[String],
        rects: &[D2D_RECT_F],
        phase_at: Instant,
        now: Instant,
        hover: Option<usize>,
        chosen: Option<(usize, Instant)>,
        exit_p: f32,
    ) {
        let s = self.scale;
        let white = rgba(255, 255, 255, 1.0);
        let veil = if self.pal.dark { rgba(255, 255, 255, 0.10) } else { rgba(0, 0, 0, 0.07) };
        unsafe {
            for (i, (label, r)) in options.iter().zip(rects).enumerate() {
                // Les puces apparaissent l'une après l'autre.
                let appear = ease_out((ms(now - phase_at) - i as f32 * 45.0) / 180.0) * (1.0 - ease_in(exit_p));
                if appear <= 0.0 {
                    continue;
                }
                let is_chosen = chosen.is_some_and(|(c, _)| c == i);
                let is_hover = hover == Some(i) && chosen.is_none();
                let h = r.bottom - r.top;
                if is_chosen {
                    self.fill_rr(with_a(self.pal.accent, appear), *r, h / 2.0);
                } else if is_hover {
                    self.fill_rr(with_a(veil, appear), *r, h / 2.0);
                    self.brush.SetColor(&with_a(self.pal.accent, 0.6 * appear));
                    self.rt.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F { left: r.left + 0.5, top: r.top + 0.5, right: r.right - 0.5, bottom: r.bottom - 0.5 },
                            radiusX: h / 2.0,
                            radiusY: h / 2.0,
                        },
                        &self.brush,
                        1.0,
                        None,
                    );
                }
                // Badge du numéro.
                let b = 18.0 * s;
                let badge = D2D_RECT_F {
                    left: r.left + 6.0 * s,
                    top: r.top + (h - b) / 2.0,
                    right: r.left + 6.0 * s + b,
                    bottom: r.top + (h - b) / 2.0 + b,
                };
                let lit = is_chosen || is_hover;
                let badge_fill = if is_chosen {
                    with_a(white, 0.30 * appear)
                } else if lit {
                    with_a(self.pal.accent, appear)
                } else {
                    with_a(self.pal.text, 0.13 * appear)
                };
                self.fill_rr(badge_fill, badge, 5.0 * s);
                let number_color = if lit { with_a(white, appear) } else { with_a(self.pal.text, 0.85 * appear) };
                self.text_in(&(i + 1).to_string(), badge, &self.badge_format, number_color);
                // Libellé.
                let label_rect = D2D_RECT_F { left: badge.right + 6.0 * s, top: r.top, right: r.right + 40.0 * s, bottom: r.bottom };
                let label_color = if is_chosen { with_a(white, appear) } else { with_a(self.pal.text, appear) };
                self.text_in(label, label_rect, &self.format, label_color);
            }
        }
    }

    /// Carte de résultat : le texte, puis deux actions en bas à droite (copier, fermer).
    /// Le texte apparaît en fondu pendant que la carte grandit ; après une copie, l'icône
    /// devient une coche verte pendant un instant.
    unsafe fn draw_result(
        &self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        hover: Option<usize>,
        phase_at: Instant,
        copied_at: Option<Instant>,
        now: Instant,
    ) {
        let s = self.scale;
        let pad = 16.0 * s;
        let appear = ease_out((ms(now - phase_at) - 90.0) / 240.0);
        let veil = if self.pal.dark { rgba(255, 255, 255, 0.10) } else { rgba(0, 0, 0, 0.07) };
        unsafe {
            // Texte, rogné à la zone prévue.
            let body = D2D_RECT_F { left: x + pad, top: y + pad, right: x + w - pad, bottom: y + h - (10.0 + 28.0 + 12.0) * s };
            self.rt.PushAxisAlignedClip(&body, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.brush.SetColor(&with_a(self.pal.text, appear));
            let wide: Vec<u16> = text.encode_utf16().collect();
            self.rt.DrawText(&wide, &self.body_format, &body, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            self.rt.PopAxisAlignedClip();

            // Actions.
            let style = self.stroke_style();
            let stroke = 1.5 * s;
            for (i, r) in self.chips.iter().enumerate() {
                if hover == Some(i) {
                    self.fill_rr(with_a(veil, appear), *r, 8.0 * s);
                }
                let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
                let u = 6.0 * s;
                if i == 0 {
                    let since_copy = copied_at.map(|c| ms(now - c));
                    if since_copy.is_some_and(|t| t < 1500.0) {
                        // Copié : coche verte.
                        self.brush.SetColor(&with_a(self.pal.success, appear));
                        let (a, b, c) = (
                            Vector2 { X: cx - u * 0.9, Y: cy + u * 0.05 },
                            Vector2 { X: cx - u * 0.2, Y: cy + u * 0.75 },
                            Vector2 { X: cx + u * 1.0, Y: cy - u * 0.7 },
                        );
                        let _ = self.rt.DrawLine(a, b, &self.brush, stroke * 1.2, style.as_ref());
                        let _ = self.rt.DrawLine(b, c, &self.brush, stroke * 1.2, style.as_ref());
                    } else {
                        // Copier : deux feuilles qui se chevauchent.
                        self.brush.SetColor(&with_a(self.pal.text, 0.75 * appear));
                        let sheet = |dx: f32, dy: f32| D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F { left: cx - u * 0.8 + dx, top: cy - u * 0.95 + dy, right: cx + u * 0.5 + dx, bottom: cy + u * 0.55 + dy },
                            radiusX: 2.0 * s,
                            radiusY: 2.0 * s,
                        };
                        let _ = self.rt.DrawRoundedRectangle(&sheet(u * 0.45, u * 0.4), &self.brush, stroke, None);
                        let _ = self.rt.DrawRoundedRectangle(&sheet(-u * 0.1, -u * 0.1), &self.brush, stroke, None);
                    }
                } else {
                    // Fermer : une croix.
                    self.brush.SetColor(&with_a(self.pal.text, 0.75 * appear));
                    let d = u * 0.8;
                    let _ = self.rt.DrawLine(Vector2 { X: cx - d, Y: cy - d }, Vector2 { X: cx + d, Y: cy + d }, &self.brush, stroke, style.as_ref());
                    let _ = self.rt.DrawLine(Vector2 { X: cx - d, Y: cy + d }, Vector2 { X: cx + d, Y: cy - d }, &self.brush, stroke, style.as_ref());
                }
            }
        }
    }

    unsafe fn text_in(&self, text: &str, rect: D2D_RECT_F, format: &IDWriteTextFormat, color: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&color);
            let wide: Vec<u16> = text.encode_utf16().collect();
            self.rt.DrawText(&wide, format, &rect, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    fn stop(&mut self, hwnd: HWND) {
        self.set_interactive(hwnd, false, 0, false);
        unsafe {
            if self.timer_on {
                let _ = KillTimer(Some(hwnd), 1);
                self.timer_on = false;
            }
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }

    unsafe fn fill_rr(&self, color: D2D1_COLOR_F, r: D2D_RECT_F, radius: f32) {
        unsafe {
            self.brush.SetColor(&color);
            self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, &self.brush);
        }
    }

    /// Fond de la pastille : ombre douce, surface, bordure fine.
    unsafe fn draw_pill(&self, x: f32, y: f32, w: f32, h: f32, frost: Option<&ID2D1BitmapBrush>) {
        let s = self.scale;
        // Capsule pour la pastille, coins arrondis modérés pour la carte de résultat.
        let r = (h / 2.0).min(22.0 * s);
        unsafe {
            for i in 0..7 {
                let grow = i as f32 * 1.7 * s;
                let a = 0.055 * (1.0 - i as f32 / 7.0) * if self.pal.dark { 1.6 } else { 1.0 };
                self.fill_rr(
                    rgba(0, 0, 0, a),
                    D2D_RECT_F { left: x - grow, top: y + 2.0 * s - grow, right: x + w + grow, bottom: y + h + 2.0 * s + grow },
                    r + grow,
                );
            }
            let body = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
            if let Some(blurred) = frost {
                // Verre dépoli : le fond flou (opaque, il recouvre l'ombre), puis une teinte du thème.
                self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: body, radiusX: r, radiusY: r }, blurred);
                let tint = if self.pal.dark { rgba(0x26, 0x26, 0x29, 0.66) } else { rgba(0xFC, 0xFC, 0xFD, 0.64) };
                self.fill_rr(tint, body, r);
            } else {
                self.fill_rr(self.pal.surface, body, r);
            }
            self.brush.SetColor(&self.pal.border);
            self.rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: x + 0.5, top: y + 0.5, right: x + w - 0.5, bottom: y + h - 0.5 },
                    radiusX: r,
                    radiusY: r,
                },
                &self.brush,
                1.0,
                None,
            );
        }
    }

    unsafe fn draw_text(&self, text: &str, x: f32, y: f32, h: f32, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        unsafe {
            self.brush.SetColor(&with_a(self.pal.text, alpha));
            let wide: Vec<u16> = text.encode_utf16().collect();
            let r = D2D_RECT_F { left: x, top: y, right: x + 360.0 * self.scale, bottom: y + h };
            self.rt.DrawText(&wide, &self.format, &r, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    unsafe fn stroke_style(&self) -> Option<windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle> {
        unsafe {
            self.d2d
                .CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        dashCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        miterLimit: 10.0,
                        dashStyle: D2D1_DASH_STYLE_SOLID,
                        dashOffset: 0.0,
                    },
                    None,
                )
                .ok()
        }
    }

    /// Spinner à la manière du ProgressRing de WinUI, coche de réussite, ou erreur.
    unsafe fn draw_icon(&self, c: Vector2, r: f32, phase: Phase, now: Instant, phase_at: Instant) {
        let s = self.scale;
        let stroke = 2.3 * s;
        let style = unsafe { self.stroke_style() };
        let t = ms(now - phase_at);
        unsafe {
            let ellipse = D2D1_ELLIPSE { point: c, radiusX: r, radiusY: r };
            match phase {
                Phase::Loading | Phase::Writing | Phase::Hidden | Phase::Choosing | Phase::Result => {
                    // Piste discrète.
                    self.brush.SetColor(&with_a(self.pal.text, 0.14));
                    self.rt.DrawEllipse(&ellipse, &self.brush, stroke, style.as_ref());
                    // Arc : rotation continue, longueur qui respire.
                    let secs = ms(now - self.spin_origin()) / 1000.0;
                    let sweep = 28.0 + 215.0 * (0.5 - 0.5 * (secs * std::f32::consts::TAU / 1.6).cos());
                    let start = (secs * 360.0 / 1.05) % 360.0 - 90.0;
                    self.arc(c, r, start, sweep, self.pal.accent, stroke, style.as_ref());
                }
                Phase::Success => {
                    let e = ease_out(t / 260.0);
                    self.brush.SetColor(&with_a(self.pal.success, e));
                    self.rt.DrawEllipse(&ellipse, &self.brush, stroke, style.as_ref());
                    // Coche tracée progressivement.
                    let p = ease_in_out((t - 90.0) / 260.0);
                    let a = Vector2 { X: c.X - 0.42 * r, Y: c.Y + 0.02 * r };
                    let b = Vector2 { X: c.X - 0.10 * r, Y: c.Y + 0.36 * r };
                    let d = Vector2 { X: c.X + 0.46 * r, Y: c.Y - 0.30 * r };
                    let (l1, l2) = (0.46 * r, 0.80 * r);
                    let drawn = p * (l1 + l2);
                    self.brush.SetColor(&self.pal.success);
                    if drawn > 0.0 {
                        let f1 = (drawn / l1).min(1.0);
                        let m = Vector2 { X: lerp(a.X, b.X, f1), Y: lerp(a.Y, b.Y, f1) };
                        let _ = self.rt.DrawLine(a, m, &self.brush, stroke, style.as_ref());
                        if drawn > l1 {
                            let f2 = ((drawn - l1) / l2).min(1.0);
                            let e2 = Vector2 { X: lerp(b.X, d.X, f2), Y: lerp(b.Y, d.Y, f2) };
                            let _ = self.rt.DrawLine(b, e2, &self.brush, stroke, style.as_ref());
                        }
                    }
                }
                Phase::Failure => {
                    let e = ease_out(t / 220.0);
                    self.brush.SetColor(&with_a(self.pal.danger, e));
                    self.rt.DrawEllipse(&ellipse, &self.brush, stroke, style.as_ref());
                    self.brush.SetColor(&self.pal.danger);
                    let _ = self.rt.DrawLine(
                        Vector2 { X: c.X, Y: c.Y - 0.46 * r },
                        Vector2 { X: c.X, Y: c.Y + 0.10 * r },
                        &self.brush, stroke, style.as_ref(),
                    );
                    let _ = self.rt.DrawLine(
                        Vector2 { X: c.X, Y: c.Y + 0.50 * r },
                        Vector2 { X: c.X, Y: c.Y + 0.51 * r },
                        &self.brush, stroke, style.as_ref(),
                    );
                }
            }
        }
    }

    /// Le spinner tourne depuis l'apparition de la pastille.
    fn spin_origin(&self) -> Instant {
        with_state(|s| s.shown_at).unwrap_or_else(Instant::now)
    }

    /// Arc de cercle (angles en degrés, 0° à droite, sens horaire).
    unsafe fn arc(
        &self,
        c: Vector2,
        r: f32,
        start_deg: f32,
        sweep_deg: f32,
        color: D2D1_COLOR_F,
        stroke: f32,
        style: Option<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
    ) {
        let pt = |deg: f32| {
            let a = deg.to_radians();
            Vector2 { X: c.X + r * a.cos(), Y: c.Y + r * a.sin() }
        };
        unsafe {
            let Ok(path) = self.d2d.CreatePathGeometry() else { return };
            let Ok(sink) = path.Open() else { return };
            sink.BeginFigure(pt(start_deg), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(start_deg + sweep_deg),
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if sweep_deg > 180.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            self.brush.SetColor(&color);
            let _ = self.rt.DrawGeometry(&path, &self.brush, stroke, style);
        }
    }

    /// Voile d'accent sur le texte sélectionné avec une bande lumineuse qui le parcourt.
    /// À la réécriture, le voile se retire de gauche à droite, comme si le texte s'effaçait.
    unsafe fn draw_shimmer(&self, now: Instant, shown_at: Instant, phase: Phase, t_phase: f32, visible: f32, enter: f32) {
        let s = self.scale;
        let accent = self.pal.accent;
        let sel = self.selection;
        let ox = self.origin.x as f32;
        let oy = self.origin.y as f32;
        let (sl, sr) = (sel.left as f32 - ox, sel.right as f32 - ox);
        let total = (sr - sl).max(1.0);

        // Ligne de retrait pendant la réécriture.
        let wipe_x = if phase == Phase::Writing { sl + total * ease_in_out(t_phase / 260.0) } else { sl };

        // Position de la bande : un passage toutes les 1,5 s.
        let secs = ms(now - shown_at) / 1000.0;
        let band_w = (total * 0.28).clamp(70.0 * s, 260.0 * s);
        let phase_t = (secs / 1.5).fract();
        let band_x = sl - band_w + (total + band_w * 2.0) * ease_in_out(phase_t);

        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: with_a(accent, 0.0) },
                D2D1_GRADIENT_STOP { position: 0.5, color: with_a(accent, 0.34) },
                D2D1_GRADIENT_STOP { position: 1.0, color: with_a(accent, 0.0) },
            ];
            let Ok(collection) = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let Ok(gradient) = self.rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 { X: band_x, Y: 0.0 },
                    endPoint: Vector2 { X: band_x + band_w, Y: 0.0 },
                },
                None,
                &collection,
            ) else { return };

            for r in &self.rects {
                let rect = D2D_RECT_F {
                    left: (r.left as f32 - ox - 2.0 * s).max(wipe_x),
                    top: r.top as f32 - oy - 1.5 * s,
                    right: r.right as f32 - ox + 2.0 * s,
                    bottom: r.bottom as f32 - oy + 1.5 * s,
                };
                if rect.right <= rect.left {
                    continue;
                }
                let radius = 4.0 * s;
                self.fill_rr(with_a(accent, 0.11 * visible * enter), rect, radius);
                let round = D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius };
                gradient.SetOpacity(visible * enter);
                self.rt.FillRoundedRectangle(&round, &gradient);
            }
            // Liseré de la ligne de retrait.
            if phase == Phase::Writing && visible > 0.0 {
                let a = 0.5 * visible;
                for r in &self.rects {
                    self.brush.SetColor(&with_a(accent, a));
                    let _ = self.rt.DrawLine(
                        Vector2 { X: wipe_x, Y: r.top as f32 - oy },
                        Vector2 { X: wipe_x, Y: r.bottom as f32 - oy },
                        &self.brush, 2.0 * s, None,
                    );
                }
            }
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_invalid() {
                SelectObject(self.mem, self.old_bitmap);
                let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            }
            let _ = DeleteDC(self.mem);
            ReleaseDC(None, self.screen);
        }
    }
}
