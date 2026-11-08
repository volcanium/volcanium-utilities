//! Widget horloge du bureau : heure et date, animations à chaque changement.
//!
//! Fenêtre « calque » Win32 dessinée avec Direct2D et DirectWrite, sur son
//! propre thread, sans WinUI : quelques Mo de mémoire et aucune charge entre
//! deux changements d'heure.
//!
//! Optimisation, par construction :
//! * pilotée par les événements : aucun minuteur ne tourne au repos ; on se
//!   réveille une seule fois à la prochaine minute (ou seconde si elles sont
//!   affichées), à la milliseconde près ;
//! * le minuteur d'animation (60 images par seconde) n'existe que pendant les
//!   ~350 ms d'une transition ;
//! * pause complète quand l'écran est éteint ou qu'une application plein écran
//!   (jeu, présentation) est active ;
//! * thread en priorité basse et en mode économie d'énergie (EcoQoS) ;
//! * un seul bitmap de la taille du widget, réutilisé ; polices, pinceau et
//!   mises en page mesurées une fois par changement de réglage.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::core::{w, GUID};
use windows_numerics::Matrix3x2;
use windows::core::BOOL;
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, MonitorFromPoint,
    MonitorFromRect, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::RegisterPowerSettingNotification;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadInformation, SetThreadPriority, ThreadPowerThrottling, THREAD_POWER_THROTTLING_CURRENT_VERSION,
    THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW, EnumWindows,
    FindWindowExW, FindWindowW, GetCursorPos, GetMessageW, GetWindowLongPtrW, GetWindowRect, KillTimer,
    PostMessageW, RegisterClassW, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TrackPopupMenu, TranslateMessage, UpdateLayeredWindow, GWL_EXSTYLE,
    HTCAPTION, HTTRANSPARENT, HWND_TOPMOST, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG,
    REGISTER_NOTIFICATION_FLAGS, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, ULW_ALPHA, WINDOWPOS,
    WM_APP, WM_DISPLAYCHANGE, WM_EXITSIZEMOVE, WM_MOVING, WM_NCHITTEST, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
    WM_NCRBUTTONUP, WM_NULL, WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_TIMECHANGE, WM_TIMER, WM_WINDOWPOSCHANGING,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, TPM_RETURNCMD,
    TPM_RIGHTBUTTON,
};

use crate::ai;
use windows::Win32::Graphics::Direct2D::{
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
};
use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
use windows::Win32::Graphics::DirectWrite::{DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_WEIGHT_SEMI_LIGHT};
use windows_numerics::Vector2;

// ---------------------------------------------------------------- réglages

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub hour24: bool,
    pub seconds: bool,
    pub show_date: bool,
    /// 0 longue (« samedi 8 novembre »), 1 courte, 2 numérique.
    pub date_format: u8,
    /// 0 petite, 1 moyenne, 2 grande.
    pub size: u8,
    /// 0 automatique (thème de Windows), 1 sombre, 2 clair, 3 sans fond.
    pub style: u8,
    /// Verrouillé : le widget laisse passer tous les clics et ne se déplace plus.
    pub locked: bool,
    /// Au premier plan ; sinon sur le bureau, sous les fenêtres.
    pub on_top: bool,
    /// Position du widget à l'écran (None : coin supérieur droit).
    pub x: Option<i32>,
    pub y: Option<i32>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            hour24: true,
            seconds: false,
            show_date: true,
            date_format: 0,
            size: 1,
            style: 0,
            locked: false,
            on_top: false,
            x: None,
            y: None,
        }
    }
}

fn settings_path() -> std::path::PathBuf {
    ai::data_dir().join("clock-widget.json")
}

pub fn load_settings() -> Settings {
    std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_settings(s: &Settings) {
    let _ = std::fs::create_dir_all(ai::data_dir());
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(settings_path(), text);
    }
}

/// Redonne au widget sa place par défaut (coin supérieur droit).
pub fn reset_position() {
    let mut s = load_settings();
    s.x = None;
    s.y = None;
    save_settings(&s);
    reload();
}

// -------------------------------------------------------- état partagé (atomiques)
//
// Lus par la procédure de fenêtre pendant que le widget est emprunté ailleurs :
// on ne passe donc jamais par le `RefCell` pour ces messages.

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static MARGIN: AtomicI32 = AtomicI32::new(0);
static CARD_W: AtomicI32 = AtomicI32::new(0);
static CARD_H: AtomicI32 = AtomicI32::new(0);
static SCALE_X100: AtomicI32 = AtomicI32::new(100);
static LOCKED: AtomicBool = AtomicBool::new(false);
static ON_TOP: AtomicBool = AtomicBool::new(false);
static HOVER: AtomicBool = AtomicBool::new(false);
/// Fenêtre du bureau (porteuse des icônes) au-dessus de laquelle on se place.
static DESKTOP: AtomicIsize = AtomicIsize::new(0);

const WM_RELOAD: u32 = WM_APP + 1;
const WM_HOVER: u32 = WM_APP + 2;
const T_TICK: usize = 1;
const T_ANIM: usize = 2;
const CMD_LOCK: usize = 1;
const CMD_HIDE: usize = 2;
const CMD_OPEN: usize = 3;

/// Recharge les réglages depuis le fichier et met le widget à jour.
pub fn reload() {
    let hwnd = WINDOW.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe { let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_RELOAD, WPARAM(0), LPARAM(0)); }
    }
}

// ---------------------------------------------------------------- utilitaires

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}
fn with_a(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a: c.a * a, ..c }
}
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn ms(d: Duration) -> f32 {
    d.as_secs_f32() * 1000.0
}

fn system_is_dark() -> bool {
    let mut light: u32 = 1;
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
    light == 0
}

/// Sépare « Samedi 8 novembre » en « Samedi » (mis en valeur) et « 8 novembre » (avec son espace).
fn split_date(date: &str) -> (&str, &str) {
    match date.find(' ') {
        Some(i) => date.split_at(i),
        None => (date, ""),
    }
}

const WEEKDAYS: [&str; 7] = ["Dimanche", "Lundi", "Mardi", "Mercredi", "Jeudi", "Vendredi", "Samedi"];
const MONTHS: [&str; 12] = [
    "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre",
    "décembre",
];

fn date_text(format: u8, weekday: usize, day: u16, month: usize, year: u16) -> String {
    let wd = WEEKDAYS[weekday % 7];
    let mo = MONTHS[(month.max(1) - 1) % 12];
    match format {
        1 => {
            let short_wd: String = wd.chars().take(3).collect();
            let short_mo: String = if mo.chars().count() > 4 { mo.chars().take(3).collect::<String>() + "." } else { mo.to_string() };
            format!("{short_wd}. {day} {short_mo}")
        }
        2 => format!("{day:02}/{month:02}/{year}"),
        _ => {
            if day == 1 { format!("{wd} 1er {mo}") } else { format!("{wd} {day} {mo}") }
        }
    }
}

// ------------------------------------------------------------------- widget

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    H1,
    H2,
    Colon,
    M1,
    M2,
    S1,
    S2,
    AmPm,
}

/// Une case de l'horloge (chiffre, deux-points, AM/PM), avec son animation de défilement.
struct Cell {
    role: Role,
    /// Rectangle dans la carte.
    rect: D2D_RECT_F,
    text: String,
    prev: String,
    changed_at: Instant,
}

struct Widget {
    hwnd: HWND,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    screen: HDC,
    mem: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    size: (i32, i32),

    s: Settings,
    dpi_scale: f32,
    /// Échelle totale : DPI de l'écran × taille choisie.
    scale: f32,
    dark_system: bool,

    fmt_time: Option<IDWriteTextFormat>,
    fmt_small: Option<IDWriteTextFormat>,
    fmt_date: Option<IDWriteTextFormat>,
    fmt_date_strong: Option<IDWriteTextFormat>,
    /// Fond « Mica » : le bureau derrière le widget, flouté, sous forme de pinceau.
    backdrop: Option<crate::frost::Frost>,
    cells: Vec<Cell>,
    date: String,
    date_prev: String,
    date_changed_at: Instant,
    date_rect: D2D_RECT_F,
    margin: f32,
    card_w: f32,
    card_h: f32,
    /// Coin supérieur gauche de la carte à l'écran.
    card_pos: POINT,

    visible: bool,
    enter_at: Instant,
    hover_from: f32,
    hover_to: f32,
    hover_at: Instant,
    display_on: bool,
    /// Plein écran / présentation détecté : on ne dessine pas.
    fullscreen: bool,
    timer: Option<usize>,
}

thread_local! {
    static WIDGET: RefCell<Option<Widget>> = const { RefCell::new(None) };
}

/// Accès au widget ; `None` si on est déjà dedans (message reçu pendant un appel système).
fn with_widget<R>(f: impl FnOnce(&mut Widget) -> R) -> Option<R> {
    WIDGET.with(|w| w.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Démarre le thread du widget.
pub fn start() {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || unsafe {
        // Priorité basse et mode économie d'énergie : l'horloge ne doit jamais gêner personne.
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        let throttle = THREAD_POWER_THROTTLING_STATE {
            Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        };
        let _ = SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            &throttle as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
        );

        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = w!("VolcaniumUtilitiesClockWidget");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: module.into(),
            lpszClassName: class,
            ..Default::default()
        });
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class, w!("Volcanium Horloge"), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None,
        ) else {
            return;
        };
        WINDOW.store(hwnd.0 as isize, Ordering::SeqCst);

        if let Some(widget) = Widget::new(hwnd) {
            WIDGET.with(|w| *w.borrow_mut() = Some(widget));
        }
        // Écran allumé ou éteint : pause automatique quand il est éteint.
        let display_state = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
        let _ = RegisterPowerSettingNotification(HANDLE(hwnd.0), &display_state, REGISTER_NOTIFICATION_FLAGS(0));

        let _ = PostMessageW(Some(hwnd), WM_RELOAD, WPARAM(0), LPARAM(0));
        let _ = tx.send(());

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    let _ = rx.recv();
}

fn loword(v: isize) -> i32 {
    (v & 0xFFFF) as u16 as i16 as i32
}
fn hiword(v: isize) -> i32 {
    ((v >> 16) & 0xFFFF) as u16 as i16 as i32
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_RELOAD => {
            with_widget(|w| w.apply_settings());
            LRESULT(0)
        }
        WM_TIMER => {
            let id = wparam.0;
            with_widget(|w| w.on_timer(id));
            LRESULT(0)
        }
        WM_HOVER => {
            with_widget(|w| w.on_hover_changed());
            LRESULT(0)
        }
        WM_NCHITTEST => {
            if LOCKED.load(Ordering::Relaxed) {
                return LRESULT(HTTRANSPARENT as isize);
            }
            let (x, y) = (loword(lparam.0), hiword(lparam.0));
            let mut r = RECT::default();
            unsafe { let _ = GetWindowRect(hwnd, &mut r); }
            let m = MARGIN.load(Ordering::Relaxed);
            let inside = x >= r.left + m
                && x < r.left + m + CARD_W.load(Ordering::Relaxed)
                && y >= r.top + m
                && y < r.top + m + CARD_H.load(Ordering::Relaxed);
            LRESULT(if inside { HTCAPTION as isize } else { HTTRANSPARENT as isize })
        }
        WM_NCMOUSEMOVE => {
            if !HOVER.swap(true, Ordering::Relaxed) {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut track);
                    let _ = PostMessageW(Some(hwnd), WM_HOVER, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_NCMOUSELEAVE => {
            if HOVER.swap(false, Ordering::Relaxed) {
                unsafe { let _ = PostMessageW(Some(hwnd), WM_HOVER, WPARAM(0), LPARAM(0)); }
            }
            LRESULT(0)
        }
        WM_MOVING => {
            // Aimantation douce aux bords de l'écran (zone de travail).
            let rect = unsafe { &mut *(lparam.0 as *mut RECT) };
            snap_to_work_area(rect);
            LRESULT(1)
        }
        WM_EXITSIZEMOVE => {
            with_widget(|w| w.after_move());
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGING => {
            // Reste au bon niveau : au-dessus du bureau (sous les fenêtres) ou au premier plan.
            let pos = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
            if pos.flags.0 & SWP_NOZORDER.0 == 0 {
                if ON_TOP.load(Ordering::Relaxed) {
                    pos.hwndInsertAfter = HWND_TOPMOST;
                } else {
                    let desktop = DESKTOP.load(Ordering::Relaxed);
                    if desktop != 0 {
                        pos.hwndInsertAfter = HWND(desktop as *mut _);
                    } else {
                        pos.flags.0 |= SWP_NOZORDER.0;
                    }
                }
            }
            LRESULT(0)
        }
        WM_NCRBUTTONUP => {
            unsafe { show_context_menu(hwnd) };
            LRESULT(0)
        }
        WM_TIMECHANGE => {
            with_widget(|w| w.refresh_now());
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            with_widget(|w| {
                w.dark_system = system_is_dark();
                w.capture_backdrop(); // fond d'écran ou thème modifié
                w.refresh_now();
            });
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DISPLAYCHANGE => {
            with_widget(|w| w.apply_settings());
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            match wparam.0 {
                // Réveil de la veille : on se resynchronise tout de suite.
                0x12 | 0x7 => {
                    with_widget(|w| w.refresh_now());
                }
                // Changement d'état de l'écran (allumé, éteint, atténué).
                0x8013 => {
                    // POWERBROADCAST_SETTING : GUID (16), DataLength (4), Data.
                    let on = unsafe { *((lparam.0 as *const u8).add(20)) } != 0;
                    with_widget(|w| w.set_display(on));
                }
                _ => {}
            }
            LRESULT(1)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn snap_to_work_area(rect: &mut RECT) {
    unsafe {
        let hmon = MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return;
        }
        let work = mi.rcWork;
        let scale = SCALE_X100.load(Ordering::Relaxed) as f32 / 100.0;
        // Aimantation discrète : courte portée, marge confortable, et maintenir Alt la supprime.
        let gap = (28.0 * scale) as i32;
        let reach = (8.0 * scale) as i32;
        if windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x12) < 0 {
            return;
        }
        let m = MARGIN.load(Ordering::Relaxed);
        let (cw, ch) = (CARD_W.load(Ordering::Relaxed), CARD_H.load(Ordering::Relaxed));
        let (left, top) = (rect.left + m, rect.top + m);
        let (right, bottom) = (left + cw, top + ch);
        let mut dx = 0;
        let mut dy = 0;
        if (left - (work.left + gap)).abs() < reach { dx = work.left + gap - left; }
        else if (right - (work.right - gap)).abs() < reach { dx = work.right - gap - right; }
        if (top - (work.top + gap)).abs() < reach { dy = work.top + gap - top; }
        else if (bottom - (work.bottom - gap)).abs() < reach { dy = work.bottom - gap - bottom; }
        rect.left += dx;
        rect.right += dx;
        rect.top += dy;
        rect.bottom += dy;
    }
}

unsafe fn show_context_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let locked = LOCKED.load(Ordering::Relaxed);
        let _ = AppendMenuW(menu, MF_STRING | if locked { MF_CHECKED } else { MF_UNCHECKED }, CMD_LOCK, w!("Verrouiller la position"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_HIDE, w!("Masquer le widget"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN, w!("Ouvrir Volcanium Utilities"));
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let _ = SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, cursor.x, cursor.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match command.0 as usize {
            CMD_LOCK => {
                let mut s = load_settings();
                s.locked = !s.locked;
                save_settings(&s);
                reload();
            }
            CMD_HIDE => {
                let mut s = load_settings();
                s.enabled = false;
                save_settings(&s);
                reload();
            }
            CMD_OPEN => crate::tray::show_main(),
            _ => {}
        }
    }
}

/// Fenêtre du bureau qui porte les icônes : on se place juste au-dessus, donc
/// sous toutes les autres fenêtres.
pub(crate) fn find_desktop_host() -> isize {
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            if FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None).is_ok() {
                *(lparam.0 as *mut isize) = hwnd.0 as isize;
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut found: isize = 0;
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut isize as isize));
        if found == 0 {
            if let Ok(progman) = FindWindowW(w!("Progman"), None) {
                found = progman.0 as isize;
            }
        }
    }
    found
}

impl Widget {
    fn new(hwnd: HWND) -> Option<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let rt = d2d
                .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    usage: D2D1_RENDER_TARGET_USAGE_NONE,
                    minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
                })
                .ok()?;
            let brush = rt.CreateSolidColorBrush(&rgba(0, 0, 0, 1.0), None).ok()?;
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            let now = Instant::now();
            Some(Self {
                hwnd,
                d2d,
                dwrite,
                rt,
                brush,
                screen,
                mem,
                bitmap: HBITMAP::default(),
                old_bitmap: HGDIOBJ::default(),
                size: (0, 0),
                s: Settings::default(),
                dpi_scale: 1.0,
                scale: 1.0,
                dark_system: system_is_dark(),
                fmt_time: None,
                fmt_small: None,
                fmt_date: None,
                fmt_date_strong: None,
                backdrop: None,
                cells: Vec::new(),
                date: String::new(),
                date_prev: String::new(),
                date_changed_at: now,
                date_rect: D2D_RECT_F::default(),
                margin: 0.0,
                card_w: 0.0,
                card_h: 0.0,
                card_pos: POINT::default(),
                visible: false,
                enter_at: now,
                hover_from: 0.0,
                hover_to: 0.0,
                hover_at: now,
                display_on: true,
                fullscreen: false,
                timer: None,
            })
        }
    }

    fn kill_timer(&mut self) {
        if let Some(id) = self.timer.take() {
            unsafe { let _ = KillTimer(Some(self.hwnd), id); }
        }
    }

    /// Applique les réglages du fichier : affichage, taille, position, niveau.
    fn apply_settings(&mut self) {
        let s = load_settings();
        self.s = s.clone();
        LOCKED.store(s.locked, Ordering::Relaxed);
        ON_TOP.store(s.on_top, Ordering::Relaxed);
        DESKTOP.store(find_desktop_host(), Ordering::Relaxed);

        unsafe {
            // Verrouillé : la fenêtre laisse passer les clics (aucun intercepteur sur le bureau).
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let transparent = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if s.locked { ex | transparent } else { ex & !transparent });
        }

        if !s.enabled {
            self.kill_timer();
            if self.visible {
                unsafe { let _ = ShowWindow(self.hwnd, SW_HIDE); }
                self.visible = false;
            }
            return;
        }

        // Écran de référence : celui de la position enregistrée, sinon l'écran principal.
        let saved = s.x.zip(s.y).map(|(x, y)| POINT { x, y });
        let probe = saved.unwrap_or_default();
        let monitor = unsafe {
            let on_screen = MonitorFromPoint(probe, MONITOR_DEFAULTTONULL);
            if saved.is_some() && !on_screen.is_invalid() {
                on_screen
            } else {
                MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
            }
        };
        let (mut dx, mut dy) = (96u32, 96u32);
        unsafe { let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy); }
        self.dpi_scale = dx as f32 / 96.0;
        self.scale = self.dpi_scale * [0.8, 1.0, 1.3][s.size.min(2) as usize];

        self.update_time(Instant::now(), true);
        self.relayout();

        // Position : enregistrée si elle est encore visible, sinon coin supérieur droit.
        let on_screen = saved.is_some_and(|p| unsafe { !MonitorFromPoint(p, MONITOR_DEFAULTTONULL).is_invalid() });
        self.card_pos = match saved {
            Some(p) if on_screen => p,
            _ => unsafe {
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(monitor, &mut mi);
                POINT {
                    x: mi.rcWork.right - self.card_w as i32 - (48.0 * self.scale) as i32,
                    y: mi.rcWork.top + (48.0 * self.scale) as i32,
                }
            },
        };
        self.place_window();

        if !self.visible {
            self.visible = true;
            self.enter_at = Instant::now();
        }
        self.refresh_now();
    }

    /// Place la fenêtre : la carte à `card_pos`, la marge d'ombre autour.
    fn place_window(&mut self) {
        let m = self.margin as i32;
        let (w, h) = self.size;
        let after = if self.s.on_top {
            HWND_TOPMOST
        } else {
            let d = DESKTOP.load(Ordering::Relaxed);
            HWND(d as *mut _)
        };
        unsafe {
            let flags = if !self.s.on_top && after.0.is_null() { SWP_NOZORDER } else { Default::default() };
            let _ = SetWindowPos(
                self.hwnd,
                Some(after),
                self.card_pos.x - m,
                self.card_pos.y - m,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | flags,
            );
        }
        self.capture_backdrop();
    }

    /// Fin d'un déplacement : on retient la position et on vérifie l'écran (DPI).
    fn after_move(&mut self) {
        let mut r = RECT::default();
        unsafe { let _ = GetWindowRect(self.hwnd, &mut r); }
        let m = self.margin as i32;
        self.card_pos = POINT { x: r.left + m, y: r.top + m };
        let mut s = load_settings();
        s.x = Some(self.card_pos.x);
        s.y = Some(self.card_pos.y);
        save_settings(&s);
        self.s.x = s.x;
        self.s.y = s.y;
        // Écran d'une autre densité : on remet le widget à l'échelle.
        let monitor = unsafe { MonitorFromPoint(self.card_pos, MONITOR_DEFAULTTONEAREST) };
        let (mut dx, mut dy) = (96u32, 96u32);
        unsafe { let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy); }
        if (dx as f32 / 96.0 - self.dpi_scale).abs() > 0.01 {
            self.dpi_scale = dx as f32 / 96.0;
            self.scale = self.dpi_scale * [0.8, 1.0, 1.3][self.s.size.min(2) as usize];
            self.relayout();
            self.place_window();
            self.refresh_now();
        } else {
            // Nouvel emplacement : le bureau derrière le widget n'est plus le même.
            self.capture_backdrop();
            self.refresh_now();
        }
    }

    fn set_display(&mut self, on: bool) {
        self.display_on = on;
        if on {
            self.refresh_now();
        } else {
            self.kill_timer();
        }
    }

    /// Redessine tout de suite et reprogramme le prochain réveil.
    fn refresh_now(&mut self) {
        if !self.visible {
            return;
        }
        let now = Instant::now();
        self.update_time(now, false);
        self.render(now);
        self.schedule(now);
    }

    fn on_hover_changed(&mut self) {
        let now = Instant::now();
        self.hover_from = self.hover_value(now);
        self.hover_to = if HOVER.load(Ordering::Relaxed) { 1.0 } else { 0.0 };
        self.hover_at = now;
        self.refresh_now();
    }

    fn hover_value(&self, now: Instant) -> f32 {
        lerp(self.hover_from, self.hover_to, ease_out(ms(now - self.hover_at) / 170.0))
    }

    fn on_timer(&mut self, id: usize) {
        let now = Instant::now();
        if id == T_TICK {
            // Pause : écran éteint, ou application plein écran (jeu, présentation).
            self.fullscreen = unsafe {
                SHQueryUserNotificationState()
                    .map(|s| s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
                    .unwrap_or(false)
            };
            // Au premier plan, ce qu'il y a derrière change : on rafraîchit le fond chaque minute.
            if self.s.on_top && !self.fullscreen {
                self.capture_backdrop();
            }
        }
        if !self.fullscreen {
            self.update_time(now, false);
            self.render(now);
        }
        self.schedule(now);
    }

    /// Y a-t-il une animation en cours ?
    fn animating(&self, now: Instant) -> bool {
        ms(now - self.enter_at) < 300.0
            || ms(now - self.date_changed_at) < 480.0
            || ms(now - self.hover_at) < 190.0
            || self.cells.iter().any(|c| ms(now - c.changed_at) < 380.0)
    }

    /// Programme le prochain réveil : image suivante pendant une animation, sinon
    /// la prochaine minute ou seconde. Un seul minuteur existe à la fois.
    fn schedule(&mut self, now: Instant) {
        self.kill_timer();
        if !self.visible || !self.display_on {
            return;
        }
        let (id, delay) = if self.fullscreen {
            (T_TICK, 4000) // on revérifie de temps en temps si le plein écran a pris fin
        } else if self.animating(now) {
            (T_ANIM, 16)
        } else {
            let t = unsafe { GetLocalTime() };
            let into_second = t.wMilliseconds as u32;
            let wait = if self.s.seconds {
                1000 - into_second
            } else {
                (60 - t.wSecond as u32) * 1000 - into_second
            };
            (T_TICK, wait + 8)
        };
        unsafe { SetTimer(Some(self.hwnd), id, delay.max(10), None); }
        self.timer = Some(id);
    }

    /// Lit l'heure et met à jour les cases (chaque changement lance son animation).
    fn update_time(&mut self, now: Instant, initial: bool) {
        let t = unsafe { GetLocalTime() };
        let hour = if self.s.hour24 { t.wHour } else { (t.wHour + 11) % 12 + 1 };
        let h1 = if !self.s.hour24 && hour < 10 { ' ' } else { char::from(b'0' + (hour / 10) as u8) };
        let digits = |v: u16| (char::from(b'0' + (v / 10) as u8), char::from(b'0' + (v % 10) as u8));
        let (m1, m2) = digits(t.wMinute);
        let (s1, s2) = digits(t.wSecond);
        let ampm = if t.wHour < 12 { "AM" } else { "PM" };
        for cell in &mut self.cells {
            let new: String = match cell.role {
                Role::H1 => h1.to_string(),
                Role::H2 => char::from(b'0' + (hour % 10) as u8).to_string(),
                Role::Colon => ":".into(),
                Role::M1 => m1.to_string(),
                Role::M2 => m2.to_string(),
                Role::S1 => s1.to_string(),
                Role::S2 => s2.to_string(),
                Role::AmPm => ampm.to_string(),
            };
            if cell.text != new {
                cell.prev = std::mem::replace(&mut cell.text, new);
                cell.changed_at = if initial { now - Duration::from_secs(5) } else { now };
            }
        }
        let date = date_text(self.s.date_format, t.wDayOfWeek as usize, t.wDay, t.wMonth as usize, t.wYear);
        if date != self.date {
            let first = self.date.is_empty();
            self.date_prev = std::mem::replace(&mut self.date, date);
            self.date_changed_at = if initial || first { now - Duration::from_secs(5) } else { now };
            // La largeur de la date peut changer la largeur de la carte.
            if !initial && !first && self.s.show_date && !self.cells.is_empty() {
                let old_w = self.card_w;
                self.relayout();
                if (self.card_w - old_w).abs() > 0.5 {
                    self.place_window();
                }
            }
        }
    }

    fn format(&self, family: windows::core::PCWSTR, weight: DWRITE_FONT_WEIGHT, size: f32, align: DWRITE_TEXT_ALIGNMENT) -> Option<IDWriteTextFormat> {
        unsafe {
            let f = self
                .dwrite
                .CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("fr-FR"))
                .ok()?;
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetTextAlignment(align);
            Some(f)
        }
    }

    /// Capture le bureau derrière le widget pour le fond « Mica » (voir `frost`). On ne le
    /// refait que si le fond a pu changer : déplacement, fond d'écran, thème.
    fn capture_backdrop(&mut self) {
        let mut rect = RECT::default();
        unsafe { let _ = GetWindowRect(self.hwnd, &mut rect); }
        let (w, h) = self.size;
        self.backdrop = crate::frost::Frost::capture(self.screen, rect.left, rect.top, w, h, 8);
    }

    /// Largeur et hauteur d'un texte avec un format donné.
    fn measure(&self, text: &str, format: &IDWriteTextFormat) -> (f32, f32) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&wide, format, 4000.0, 400.0) else { return (0.0, 0.0) };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            (m.widthIncludingTrailingWhitespace, m.height)
        }
    }

    /// Mise en page : polices, cases, taille de la carte et de la fenêtre.
    fn relayout(&mut self) {
        let u = self.scale;
        let time_size = 64.0 * u;
        let small_size = 24.0 * u;
        let date_size = 15.0 * u;
        let fmt_time = self.format(w!("Segoe UI Variable Display"), DWRITE_FONT_WEIGHT_SEMI_LIGHT, time_size, DWRITE_TEXT_ALIGNMENT_CENTER);
        let fmt_small = self.format(w!("Segoe UI Variable Display"), DWRITE_FONT_WEIGHT_MEDIUM, small_size, DWRITE_TEXT_ALIGNMENT_CENTER);
        let fmt_date = self.format(w!("Segoe UI Variable Text"), DWRITE_FONT_WEIGHT_MEDIUM, date_size, DWRITE_TEXT_ALIGNMENT_LEADING);
        let fmt_date_strong = self.format(w!("Segoe UI Variable Text"), DWRITE_FONT_WEIGHT_SEMI_BOLD, date_size, DWRITE_TEXT_ALIGNMENT_LEADING);
        let (Some(ft), Some(fs), Some(fd)) = (&fmt_time, &fmt_small, &fmt_date) else { return };
        let Some(fds) = &fmt_date_strong else { return };

        // Chiffres à largeur fixe : la mise en page ne bouge jamais quand l'heure change.
        let widest = |f: &IDWriteTextFormat| (0..10).map(|d| self.measure(&d.to_string(), f).0).fold(0.0f32, f32::max);
        let big_w = widest(ft);
        let small_w = widest(fs);
        let colon_w = self.measure(":", ft).0 * 0.78;
        let (_, time_h) = self.measure("0", ft);
        let (_, small_h) = self.measure("0", fs);
        let ampm_w = self.measure("AM", fs).0.max(self.measure("PM", fs).0);

        let pad_x = 28.0 * u;
        let pad_y = 20.0 * u;
        let now = Instant::now();
        let old: std::collections::HashMap<u8, (String, String, Instant)> = self
            .cells
            .iter()
            .map(|c| (c.role as u8, (c.text.clone(), c.prev.clone(), c.changed_at)))
            .collect();
        let mut cells = Vec::new();
        let mut x = pad_x;
        let big_top = pad_y;
        let push = |cells: &mut Vec<Cell>, role: Role, x: f32, w: f32, top: f32, h: f32| {
            let (text, prev, at) = old.get(&(role as u8)).cloned().unwrap_or((String::new(), String::new(), now - Duration::from_secs(5)));
            cells.push(Cell { role, rect: D2D_RECT_F { left: x, top, right: x + w, bottom: top + h }, text, prev, changed_at: at });
        };
        for (role, w) in [(Role::H1, big_w), (Role::H2, big_w), (Role::Colon, colon_w), (Role::M1, big_w), (Role::M2, big_w)] {
            push(&mut cells, role, x, w, big_top, time_h);
            x += w;
        }
        // Secondes et AM/PM : petits, alignés sur le bas des grands chiffres.
        let small_top = big_top + time_h * 0.93 - small_h;
        if self.s.seconds {
            x += 8.0 * u;
            push(&mut cells, Role::S1, x, small_w, small_top, small_h);
            x += small_w;
            push(&mut cells, Role::S2, x, small_w, small_top, small_h);
            x += small_w;
        }
        if !self.s.hour24 {
            x += 8.0 * u;
            push(&mut cells, Role::AmPm, x, ampm_w, small_top, small_h);
            x += ampm_w;
        }
        let row_w = x - pad_x;

        let mut content_w = row_w;
        let mut card_h = pad_y * 2.0 + time_h;
        if self.s.show_date {
            let (head, tail) = split_date(&self.date);
            let (hw, dh) = self.measure(head, fds);
            let dw = hw + self.measure(tail, fd).0;
            content_w = content_w.max(dw + 2.0 * u);
            self.date_rect = D2D_RECT_F {
                left: pad_x,
                top: card_h - pad_y + 2.0 * u,
                right: pad_x + content_w,
                bottom: card_h - pad_y + 2.0 * u + dh,
            };
            card_h += dh + 2.0 * u;
        }
        self.cells = cells;
        self.card_w = content_w + pad_x * 2.0;
        self.card_h = card_h;
        self.margin = 40.0 * u;
        self.fmt_time = fmt_time;
        self.fmt_small = fmt_small;
        self.fmt_date = fmt_date;
        self.fmt_date_strong = fmt_date_strong;

        MARGIN.store(self.margin as i32, Ordering::Relaxed);
        CARD_W.store(self.card_w as i32, Ordering::Relaxed);
        CARD_H.store(self.card_h as i32, Ordering::Relaxed);
        SCALE_X100.store((u * 100.0) as i32, Ordering::Relaxed);
        self.resize((self.card_w + 2.0 * self.margin).ceil() as i32, (self.card_h + 2.0 * self.margin).ceil() as i32);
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

    // ----------------------------------------------------------------- dessin

    fn dark_card(&self) -> bool {
        match self.s.style {
            1 => true,
            2 => false,
            _ => self.dark_system,
        }
    }

    unsafe fn text_at(&self, text: &str, rect: D2D_RECT_F, format: &IDWriteTextFormat, color: D2D1_COLOR_F, dy: f32, shadow: bool) {
        if text.is_empty() || text == " " {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let shifted = D2D_RECT_F { top: rect.top + dy, bottom: rect.bottom + dy, ..rect };
        unsafe {
            if shadow {
                self.brush.SetColor(&rgba(0, 0, 0, 0.35 * color.a));
                let s = D2D_RECT_F { top: shifted.top + 1.5 * self.scale, bottom: shifted.bottom + 1.5 * self.scale, ..shifted };
                self.rt.DrawText(&wide, format, &s, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            }
            self.brush.SetColor(&color);
            self.rt.DrawText(&wide, format, &shifted, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// Texte qui défile : l'ancien monte et s'efface, le nouveau monte depuis le bas.
    /// Date en deux tons : `strong` pour le premier mot, `normal` pour la suite.
    unsafe fn date_run(&self, text: &str, rect: D2D_RECT_F, strong: &IDWriteTextFormat, normal: &IDWriteTextFormat, primary: D2D1_COLOR_F, secondary: D2D1_COLOR_F, dy: f32, alpha: f32, shadow: bool) {
        let (head, tail) = split_date(text);
        let head_w = self.measure(head, strong).0;
        unsafe {
            self.text_at(head, rect, strong, with_a(primary, 0.92 * alpha), dy, shadow);
            if !tail.is_empty() {
                let rest = D2D_RECT_F { left: rect.left + head_w, ..rect };
                self.text_at(tail, rest, normal, with_a(secondary, alpha), dy, shadow);
            }
        }
    }

    /// Comme `rolling`, pour la date en deux tons (changement à minuit).
    unsafe fn rolling_date(&self, now: Instant, current: &str, previous: &str, rect: D2D_RECT_F, strong: &IDWriteTextFormat, normal: &IDWriteTextFormat, primary: D2D1_COLOR_F, secondary: D2D1_COLOR_F, travel: f32, shadow: bool) {
        let t = ease_out(ms(now - self.date_changed_at) / 340.0);
        unsafe {
            if t >= 1.0 || previous.is_empty() {
                self.date_run(current, rect, strong, normal, primary, secondary, 0.0, 1.0, shadow);
                return;
            }
            let clip = D2D_RECT_F { top: rect.top - travel * 0.2, bottom: rect.bottom + travel * 0.2, ..rect };
            self.rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.date_run(previous, rect, strong, normal, primary, secondary, -t * travel, 1.0 - t, shadow);
            self.date_run(current, rect, strong, normal, primary, secondary, (1.0 - t) * travel, t, shadow);
            self.rt.PopAxisAlignedClip();
        }
    }

    unsafe fn rolling(&self, now: Instant, at: Instant, current: &str, previous: &str, rect: D2D_RECT_F, format: &IDWriteTextFormat, color: D2D1_COLOR_F, travel: f32, shadow: bool) {
        let t = ease_out(ms(now - at) / 340.0);
        unsafe {
            if t >= 1.0 || previous.is_empty() {
                self.text_at(current, rect, format, color, 0.0, shadow);
                return;
            }
            let clip = D2D_RECT_F { top: rect.top - travel * 0.2, bottom: rect.bottom + travel * 0.2, ..rect };
            self.rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.text_at(previous, rect, format, with_a(color, 1.0 - t), -t * travel, shadow);
            self.text_at(current, rect, format, with_a(color, t), (1.0 - t) * travel, shadow);
            self.rt.PopAxisAlignedClip();
        }
    }

    fn render(&mut self, now: Instant) {
        let (w, h) = self.size;
        if w <= 0 || h <= 0 || self.cells.is_empty() {
            return;
        }
        let (Some(ft), Some(fs), Some(fd)) = (self.fmt_time.clone(), self.fmt_small.clone(), self.fmt_date.clone()) else { return };
        let Some(fds) = self.fmt_date_strong.clone() else { return };
        let u = self.scale;
        let m = self.margin;
        let dark = self.dark_card();
        let no_fill = self.s.style == 3;
        // Sans fond, le texte suit le thème de Windows.
        let text_dark = if no_fill { self.dark_system } else { dark };
        let primary = if text_dark { rgba(255, 255, 255, 0.96) } else { rgba(22, 22, 24, 0.92) };
        let secondary = with_a(primary, 0.66);
        let accent = rgba(0xFF, 0x71, 0x4D, 1.0);

        let enter = ease_out(ms(now - self.enter_at) / 280.0);
        let hover = self.hover_value(now);
        let card = D2D_RECT_F { left: m, top: m, right: m + self.card_w, bottom: m + self.card_h };
        let radius = 24.0 * u;

        unsafe {
            let rt = &self.rt;
            if rt.BindDC(self.mem, &RECT { left: 0, top: 0, right: w, bottom: h }).is_err() {
                return;
            }
            // Le pinceau du fond flou se crée sur la cible de rendu une fois liée.
            let backdrop_brush = self.backdrop.as_mut().and_then(|f| f.brush(rt));
            rt.BeginDraw();
            let _ = rt.Clear(Some(&rgba(0, 0, 0, 0.0)));

            // Apparition : léger zoom depuis le centre.
            let zoom = lerp(0.965, 1.0, enter);
            let (cx, cy) = ((card.left + card.right) / 2.0, (card.top + card.bottom) / 2.0);
            rt.SetTransform(&Matrix3x2 { M11: zoom, M12: 0.0, M21: 0.0, M22: zoom, M31: cx - cx * zoom, M32: cy - cy * zoom });

            if !no_fill {
                // Ombre douce.
                for i in 0..8 {
                    let grow = i as f32 * 2.2 * u;
                    let a = 0.05 * (1.0 - i as f32 / 8.0) * if dark { 1.5 } else { 0.8 };
                    self.brush.SetColor(&rgba(0, 0, 0, a));
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F { left: card.left - grow, top: card.top + 4.0 * u - grow, right: card.right + grow, bottom: card.bottom + 4.0 * u + grow },
                            radiusX: radius + grow,
                            radiusY: radius + grow,
                        },
                        &self.brush,
                    );
                }
                // Mica : le bureau derrière le widget, flouté, sous une couche de teinte du thème.
                let round = D2D1_ROUNDED_RECT { rect: card, radiusX: radius, radiusY: radius };
                if let Some(backdrop) = &backdrop_brush {
                    rt.FillRoundedRectangle(&round, backdrop);
                }
                let tint = if dark { rgba(32, 32, 32, 0.74) } else { rgba(243, 243, 243, 0.70) };
                self.brush.SetColor(&tint);
                rt.FillRoundedRectangle(&round, &self.brush);

                // Liseré dégradé (plus clair en haut, comme une arête qui capte la lumière) ;
                // il passe à l'orange au survol.
                let rim = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: card.left + 0.5, top: card.top + 0.5, right: card.right - 0.5, bottom: card.bottom - 0.5 },
                    radiusX: radius,
                    radiusY: radius,
                };
                let (rim_top, rim_bottom) = if dark {
                    (rgba(255, 255, 255, 0.20), rgba(255, 255, 255, 0.05))
                } else {
                    (rgba(255, 255, 255, 0.90), rgba(0, 0, 0, 0.10))
                };
                let stops = [
                    D2D1_GRADIENT_STOP { position: 0.0, color: rim_top },
                    D2D1_GRADIENT_STOP { position: 1.0, color: rim_bottom },
                ];
                if let Ok(collection) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
                    if let Ok(gradient) = rt.CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: Vector2 { X: 0.0, Y: card.top },
                            endPoint: Vector2 { X: 0.0, Y: card.bottom },
                        },
                        None,
                        &collection,
                    ) {
                        rt.DrawRoundedRectangle(&rim, &gradient, 1.0, None);
                    }
                }
                if hover > 0.01 {
                    self.brush.SetColor(&with_a(accent, 0.6 * hover));
                    rt.DrawRoundedRectangle(&rim, &self.brush, 1.2 * u, None);
                }
            }

            // Cases de l'horloge (coordonnées relatives à la carte).
            for cell in &self.cells {
                let rect = D2D_RECT_F {
                    left: card.left + cell.rect.left,
                    top: card.top + cell.rect.top,
                    right: card.left + cell.rect.right,
                    bottom: card.top + cell.rect.bottom,
                };
                match cell.role {
                    Role::Colon => {
                        let nudge = D2D_RECT_F { top: rect.top - 3.0 * u, bottom: rect.bottom - 3.0 * u, ..rect };
                        self.text_at(":", nudge, &ft, accent, 0.0, no_fill);
                    }
                    Role::S1 | Role::S2 | Role::AmPm => {
                        self.rolling(now, cell.changed_at, &cell.text, &cell.prev, rect, &fs, secondary, 12.0 * u, no_fill);
                    }
                    _ => {
                        self.rolling(now, cell.changed_at, &cell.text, &cell.prev, rect, &ft, primary, 30.0 * u, no_fill);
                    }
                }
            }
            if self.s.show_date {
                let r = D2D_RECT_F {
                    left: card.left + self.date_rect.left,
                    top: card.top + self.date_rect.top,
                    right: card.left + self.date_rect.right,
                    bottom: card.top + self.date_rect.bottom,
                };
                // Date en deux tons : le jour de la semaine en valeur, le reste en retrait.
                self.rolling_date(now, &self.date, &self.date_prev, r, &fds, &fd, primary, secondary, 9.0 * u, no_fill);
            }

            rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
            let _ = rt.EndDraw(None, None);

            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: (enter.clamp(0.0, 1.0) * 255.0) as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let size = SIZE { cx: w, cy: h };
            let zero = POINT { x: 0, y: 0 };
            // Position inchangée (`None`) : c'est `SetWindowPos` ou le déplacement qui la gère.
            let _ = UpdateLayeredWindow(self.hwnd, Some(self.screen), None, Some(&size), Some(self.mem), Some(&zero), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
    }
}

impl Drop for Widget {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_invalid() {
                SelectObject(self.mem, self.old_bitmap);
                let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            }
            let _ = DeleteDC(self.mem);
            ReleaseDC(None, self.screen);
        }
        let _ = (&self.d2d, &self.rt);
    }
}
