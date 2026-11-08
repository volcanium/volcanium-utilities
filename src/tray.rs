//! Zone de notification : fermer la fenêtre principale la réduit ici, pour que
//! les raccourcis et les widgets continuent de fonctionner. Clic sur l'icône
//! pour rouvrir, clic droit pour le menu (Ouvrir, Quitter).

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    DefSubclassProc, SetWindowSubclass, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, PostMessageW, RegisterClassW,
    RegisterWindowMessageW, SendMessageW, SetForegroundWindow, ShowWindow, ShowWindowAsync, TrackPopupMenu, TranslateMessage,
    SetWindowPos, HICON, MINMAXINFO, MF_SEPARATOR, MF_STRING, MSG, SM_CXICON, SM_CXSMICON, SWP_NOACTIVATE, SWP_NOZORDER, WM_GETMINMAXINFO, WM_SETICON, SW_HIDE, SW_RESTORE, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

// Taille de la fenêtre principale, en pixels indépendants de la densité : taille au
// lancement et taille minimale (en dessous, la mise en page n'a plus de sens). Pas de
// taille maximale : la fenêtre peut être agrandie à volonté.
const START_SIZE: (i32, i32) = (980, 680);
const MIN_SIZE: (i32, i32) = (780, 540);

/// Fenêtre principale (WinUI), pour la rouvrir depuis l'icône.
static MAIN: AtomicIsize = AtomicIsize::new(0);
const WM_TRAY: u32 = WM_APP + 30;
const ID_OPEN: usize = 1;
const ID_QUIT: usize = 2;

/// Fermer la fenêtre principale la masque au lieu de quitter. À appeler depuis
/// le thread de l'interface, une fois la fenêtre créée.
pub fn attach_main_window(hwnd: HWND) {
    MAIN.store(hwnd.0 as isize, Ordering::SeqCst);
    unsafe {
        // Icône de la barre des tâches et d'Alt+Tab : la même que celle de la zone de notification.
        configure_size(hwnd);
        for (kind, metric) in [(0usize, SM_CXSMICON), (1usize, SM_CXICON)] {
            if let Some(icon) = make_icon(GetSystemMetrics(metric).max(16)) {
                let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(kind)), Some(LPARAM(icon.0 as isize)));
            }
        }
        let _ = SetWindowSubclass(hwnd, Some(main_subclass), 1, 0);
    }
}

unsafe extern "system" fn main_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_GETMINMAXINFO {
        // Limites de taille : la fenêtre ne peut être ni trop petite ni démesurée.
        let scale = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
        let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
        info.ptMinTrackSize = POINT { x: (MIN_SIZE.0 as f32 * scale) as i32, y: (MIN_SIZE.1 as f32 * scale) as i32 };
        return LRESULT(0);
    }
    if msg == WM_CLOSE {
        unsafe { let _ = ShowWindow(hwnd, SW_HIDE); }
        return LRESULT(0);
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Taille initiale, centrée sur l'écran principal.
unsafe fn configure_size(hwnd: HWND) {
    unsafe {
        let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
        let (w, h) = ((START_SIZE.0 as f32 * scale) as i32, (START_SIZE.1 as f32 * scale) as i32);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let _ = GetMonitorInfoW(monitor, &mut info);
        let work = info.rcWork;
        let (x, y) = (work.left + ((work.right - work.left) - w) / 2, work.top + ((work.bottom - work.top) - h) / 2);
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// Rouvre et met au premier plan la fenêtre principale.
pub fn show_main() {
    let hwnd = MAIN.load(Ordering::SeqCst);
    if hwnd != 0 {
        let hwnd = HWND(hwnd as *mut _);
        unsafe {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Démarre le thread de l'icône.
pub fn start() {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = w!("VolcaniumUtilitiesTray");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(tray_proc),
            hInstance: module.into(),
            lpszClassName: class,
            ..Default::default()
        });
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW, class, w!("Volcanium Utilities"), WS_POPUP, 0, 0, 0, 0, None, None,
            Some(module.into()), None,
        ) else {
            return;
        };
        add_icon(hwnd);
        let _ = tx.send(());

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    let _ = rx.recv();
}

unsafe fn add_icon(hwnd: HWND) {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let Some(icon) = (unsafe { make_icon(size) }) else { return };
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon,
        ..Default::default()
    };
    let tip: Vec<u16> = "Volcanium Utilities".encode_utf16().collect();
    data.szTip[..tip.len()].copy_from_slice(&tip);
    unsafe { let _ = Shell_NotifyIconW(NIM_ADD, &data); }
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Message envoyé par l'explorateur quand la barre des tâches est recréée.
    static TASKBAR_CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let created = *TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    if msg == created {
        unsafe { add_icon(hwnd) };
        return LRESULT(0);
    }
    if msg == WM_TRAY {
        match (lparam.0 & 0xFFFF) as u32 {
            WM_LBUTTONUP => show_main(),
            WM_RBUTTONUP => unsafe { show_menu(hwnd) },
            _ => {}
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN, w!("Ouvrir Volcanium Utilities"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quitter"));
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        // Sans cela, le menu ne se ferme pas quand on clique ailleurs.
        let _ = SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, cursor.x, cursor.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match command.0 as usize {
            ID_OPEN => show_main(),
            ID_QUIT => {
                let data = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &data);
                std::process::exit(0);
            }
            _ => {}
        }
    }
}

/// Icône de l'application, à la taille demandée (voir `appicon`).
pub(crate) unsafe fn make_icon(size: i32) -> Option<HICON> {
    crate::appicon::hicon(size)
}
