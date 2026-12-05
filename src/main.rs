#![windows_subsystem = "windows"]

mod config;
mod engine;
mod generator;
mod icon;
mod renderer;
mod settings_ui;

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardState, RegisterHotKey, ReleaseCapture, SetCapture, ToUnicode,
    UnregisterHotKey, MOD_CONTROL, MOD_SHIFT, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_ESCAPE,
    VK_LWIN, VK_MENU, VK_OEM_COMMA, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallNextHookEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, FindWindowExW, FindWindowW, GetAncestor, GetClassNameW,
    GetCursorPos, GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowRect, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW,
    ShowWindow, TrackPopupMenu, TranslateMessage, UnhookWindowsHookEx, GA_ROOT, GWLP_HWNDPARENT,
    GWLP_USERDATA, HC_ACTION, HHOOK, HTCLIENT, HWND_BOTTOM, HWND_TOPMOST, ICON_BIG, ICON_SMALL,
    IDC_IBEAM, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
    MSG, MSLLHOOKSTRUCT, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_SHOWNA, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WINDOWPOS, WM_APP, WM_CREATE, WM_DESTROY, WM_DPICHANGED, WM_HOTKEY, WM_KEYDOWN,
    WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETICON, WM_SIZE, WM_SYSKEYDOWN, WM_TIMER,
    WM_WINDOWPOSCHANGING, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_VISIBLE,
};

use config::AppConfig;
use engine::TypingEngine;
use icon::create_minimal_icon;
use renderer::Renderer;
use settings_ui::{current_settings_config, open_settings_window, WM_SETTINGS_CHANGED};

const WM_TRAY_ICON: u32 = WM_APP + 1;
const WM_HOOK_CHAR: u32 = WM_APP + 2;
const WM_HOOK_BACKSPACE: u32 = WM_APP + 3;
const WM_HOOK_CTRL_BACKSPACE: u32 = WM_APP + 4;
const WM_HOOK_ESCAPE: u32 = WM_APP + 5;
const WM_HOOK_NEW_FLOW: u32 = WM_APP + 6;
const WM_HOOK_TOGGLE_BLUR: u32 = WM_APP + 7;
const WM_HOOK_OPEN_SETTINGS: u32 = WM_APP + 8;

const HOTKEY_SUMMON: i32 = 1;
const TIMER_FRAME: usize = 1;

const MENU_SETTINGS: usize = 1001;
const MENU_TOGGLE_BLUR: usize = 1002;
const MENU_TOGGLE_TOPMOST: usize = 1005;
const MENU_RESTART_STORY: usize = 1006;
const MENU_QUIT: usize = 1007;

const LOGICAL_WIDTH: f32 = 880.0;
const LOGICAL_HEIGHT: f32 = 156.0;

static ACTIVE_TYPING_ATOMIC: AtomicBool = AtomicBool::new(false);
static TARGET_CHAR_ATOMIC: AtomicU32 = AtomicU32::new(0);
static MAIN_HWND_RAW: AtomicIsize = AtomicIsize::new(0);

struct AppState {
    config: AppConfig,
    engine: TypingEngine,
    renderer: Option<Renderer>,
    active_typing: bool,
    in_menu: bool,
    needs_redraw: bool,
    animating: bool,
    kb_hook: Option<HHOOK>,
    mouse_hook: Option<HHOOK>,
    last_tick: Instant,
    last_backdrop_refresh: Instant,
    dragging: bool,
    drag_moved: bool,
    drag_start_cursor: POINT,
    drag_start_win: POINT,
}

fn sync_target_char(engine: &TypingEngine) {
    let code = engine.current_target_char().map(|c| c as u32).unwrap_or(0);
    TARGET_CHAR_ATOMIC.store(code, Ordering::Relaxed);
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("KeyflowWidgetWindow");

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_IBEAM).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let config = AppConfig::load();
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);

        let mut ex_style = WS_EX_TOOLWINDOW | WS_EX_LAYERED;
        if config.always_on_top {
            ex_style |= WS_EX_TOPMOST;
        }

        let init_w = LOGICAL_WIDTH as i32;
        let init_h = LOGICAL_HEIGHT as i32;
        let init_x = config.window_x.unwrap_or((screen_w - init_w) / 2);
        let init_y = config.window_y.unwrap_or((screen_h as f32 * 0.66) as i32);

        let engine = TypingEngine::new();
        sync_target_char(&engine);

        let state = Box::new(AppState {
            config,
            engine,
            renderer: None,
            active_typing: false,
            in_menu: false,
            needs_redraw: true,
            animating: true,
            kb_hook: None,
            mouse_hook: None,
            last_tick: Instant::now(),
            last_backdrop_refresh: Instant::now(),
            dragging: false,
            drag_moved: false,
            drag_start_cursor: POINT::default(),
            drag_start_win: POINT::default(),
        });

        let hwnd = CreateWindowExW(
            ex_style,
            class_name,
            w!("Keyflow"),
            WS_POPUP | WS_VISIBLE,
            init_x,
            init_y,
            init_w,
            init_h,
            None,
            None,
            hinst,
            Some(Box::into_raw(state) as *const _),
        )
        .expect("Failed to create Keyflow window");

        MAIN_HWND_RAW.store(hwnd.0 as isize, Ordering::Relaxed);

        let dpi = GetDpiForWindow(hwnd) as f32;
        let scale = if dpi > 0.0 { dpi / 96.0 } else { 1.0 };
        let phys_w = (LOGICAL_WIDTH * scale).round() as i32;
        let phys_h = (LOGICAL_HEIGHT * scale).round() as i32;
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            phys_w,
            phys_h,
            SWP_NOMOVE | SWP_NOACTIVATE,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNA);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        CoUninitialize();
    }
}

unsafe fn find_desktop_host() -> HWND {
    unsafe {
        if let Ok(progman) = FindWindowW(w!("Progman"), None) {
            if !progman.0.is_null() {
                if let Ok(def_view) = FindWindowExW(progman, None, w!("SHELLDLL_DefView"), None) {
                    if !def_view.0.is_null() {
                        return progman;
                    }
                }
            }
        }
        let mut worker = HWND::default();
        loop {
            match FindWindowExW(HWND::default(), worker, w!("WorkerW"), None) {
                Ok(w_hwnd) if !w_hwnd.0.is_null() => {
                    if let Ok(def_view) = FindWindowExW(w_hwnd, None, w!("SHELLDLL_DefView"), None) {
                        if !def_view.0.is_null() {
                            return w_hwnd;
                        }
                    }
                    worker = w_hwnd;
                }
                _ => break,
            }
        }
        FindWindowW(w!("Progman"), None).unwrap_or_default()
    }
}

unsafe fn get_class_name(hwnd: HWND) -> String {
    unsafe {
        if hwnd.0.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf);
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

unsafe fn is_desktop_class(hwnd: HWND) -> bool {
    unsafe {
        let class = get_class_name(hwnd);
        class == "Progman" || class == "WorkerW" || class == "SHELLDLL_DefView"
    }
}

unsafe fn is_on_desktop(self_hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == self_hwnd {
            return true;
        }
        if is_desktop_class(fg) || is_desktop_class(GetAncestor(fg, GA_ROOT)) {
            return true;
        }
        let class = get_class_name(fg);
        class == "Shell_TrayWnd" || class == "Shell_SecondaryTrayWnd"
    }
}

unsafe fn translate_vk_to_char(vk: u32, scan_code: u32) -> Option<char> {
    unsafe {
        let mut ks = [0u8; 256];
        let _ = GetKeyboardState(&mut ks);
        if (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 {
            ks[VK_SHIFT.0 as usize] = 0x80;
        }
        let mut buf = [0u16; 4];
        let n = ToUnicode(vk, scan_code, Some(&ks), &mut buf, 0);
        if n == 1 {
            char::from_u32(buf[0] as u32).filter(|c| !c.is_control())
        } else {
            None
        }
    }
}

unsafe extern "system" fn ll_keyboard_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let msg_id = wparam.0 as u32;
            if msg_id == WM_KEYDOWN || msg_id == WM_SYSKEYDOWN {
                let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                let injected = (kb.flags.0 & LLKHF_INJECTED.0) != 0;
                let raw_hwnd = MAIN_HWND_RAW.load(Ordering::Relaxed);

                if !injected && raw_hwnd != 0 {
                    let target = HWND(raw_hwnd as *mut _);
                    let vk = kb.vkCode;
                    let ctrl = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                    let alt = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                    let lwin = (GetAsyncKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0;
                    let rwin = (GetAsyncKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0;

                    if ACTIVE_TYPING_ATOMIC.load(Ordering::Relaxed) {
                        if !alt && !lwin && !rwin {
                            if vk == VK_ESCAPE.0 as u32 {
                                let _ = PostMessageW(target, WM_HOOK_ESCAPE, WPARAM(0), LPARAM(0));
                                return LRESULT(1);
                            }
                            if vk == VK_BACK.0 as u32 {
                                let msg = if ctrl {
                                    WM_HOOK_CTRL_BACKSPACE
                                } else {
                                    WM_HOOK_BACKSPACE
                                };
                                let _ = PostMessageW(target, msg, WPARAM(0), LPARAM(0));
                                return LRESULT(1);
                            }
                            if ctrl {
                                if vk == b'L' as u32 {
                                    let _ = PostMessageW(target, WM_HOOK_NEW_FLOW, WPARAM(0), LPARAM(0));
                                    return LRESULT(1);
                                }
                                if vk == b'B' as u32 {
                                    let _ = PostMessageW(target, WM_HOOK_TOGGLE_BLUR, WPARAM(0), LPARAM(0));
                                    return LRESULT(1);
                                }
                                if vk == VK_OEM_COMMA.0 as u32 {
                                    let _ = PostMessageW(target, WM_HOOK_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
                                    return LRESULT(1);
                                }
                            } else if let Some(ch) = translate_vk_to_char(vk, kb.scanCode) {
                                // Swallow all printable keys while active so desktop icons aren't selected
                                let _ = PostMessageW(target, WM_HOOK_CHAR, WPARAM(ch as usize), LPARAM(0));
                                return LRESULT(1);
                            }
                        }
                    } else if !ctrl && !alt && !lwin && !rwin && is_on_desktop(target) {
                        let target_code = TARGET_CHAR_ATOMIC.load(Ordering::Relaxed);
                        if target_code != 0 {
                            // FlowPrompts mode: activate ONLY when pressed key matches next expected letter
                            if let Some(target_ch) = char::from_u32(target_code) {
                                if let Some(pressed_ch) = translate_vk_to_char(vk, kb.scanCode) {
                                    if pressed_ch == target_ch {
                                        let _ = PostMessageW(
                                            target,
                                            WM_HOOK_CHAR,
                                            WPARAM(pressed_ch as usize),
                                            LPARAM(0),
                                        );
                                        return LRESULT(1);
                                    }
                                }
                            }
                        } else if (0x41..=0x5A).contains(&vk) {
                            // FreeType mode: activate on any letter A-Z
                            let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                            let caps = (GetAsyncKeyState(VK_CAPITAL.0 as i32) as u16 & 0x0001) != 0;
                            let base = (vk as u8) as char;
                            let ch = if shift ^ caps {
                                base
                            } else {
                                base.to_ascii_lowercase()
                            };
                            let _ = PostMessageW(target, WM_HOOK_CHAR, WPARAM(ch as usize), LPARAM(0));
                            return LRESULT(1);
                        }
                    }
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

unsafe extern "system" fn ll_mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && ACTIVE_TYPING_ATOMIC.load(Ordering::Relaxed) {
            let msg_id = wparam.0 as u32;
            if msg_id == WM_LBUTTONDOWN || msg_id == WM_RBUTTONDOWN {
                let raw_hwnd = MAIN_HWND_RAW.load(Ordering::Relaxed);
                if raw_hwnd != 0 {
                    let target = HWND(raw_hwnd as *mut _);
                    let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                    let mut rc = RECT::default();
                    if GetWindowRect(target, &mut rc).is_ok() {
                        let inside = ms.pt.x >= rc.left
                            && ms.pt.x <= rc.right
                            && ms.pt.y >= rc.top
                            && ms.pt.y <= rc.bottom;
                        if !inside {
                            let _ = PostMessageW(target, WM_HOOK_ESCAPE, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

unsafe fn add_tray_icon(hwnd: HWND) {
    unsafe {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_ICON;
        nid.hIcon = create_minimal_icon();

        let tip = w!("Keyflow — Home Screen Flow Typing");
        let tip_slice = tip.as_wide();
        let copy_len = tip_slice.len().min(nid.szTip.len() - 1);
        nid.szTip[..copy_len].copy_from_slice(&tip_slice[..copy_len]);

        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    unsafe {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

unsafe fn apply_z_order(hwnd: HWND, always_on_top: bool) {
    unsafe {
        if always_on_top {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        } else {
            let desktop = find_desktop_host();
            if !desktop.0.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, desktop.0 as isize);
            }
            let _ = SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

unsafe fn show_context_menu(hwnd: HWND, state: &mut AppState) {
    unsafe {
        let menu = match CreatePopupMenu() {
            Ok(m) => m,
            Err(_) => return,
        };

        let _ = AppendMenuW(menu, MF_STRING, MENU_SETTINGS, w!("Settings...  (Ctrl+,)"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        let blur_flag = if state.config.blur_enabled {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
        let _ = AppendMenuW(
            menu,
            MF_STRING | blur_flag,
            MENU_TOGGLE_BLUR,
            w!("Radial Blur  (Ctrl+B)"),
        );

        let top_flag = if state.config.always_on_top {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
        let _ = AppendMenuW(
            menu,
            MF_STRING | top_flag,
            MENU_TOGGLE_TOPMOST,
            w!("Always on Top"),
        );
        let _ = AppendMenuW(menu, MF_STRING, MENU_RESTART_STORY, w!("New Story  (Ctrl+L)"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit Keyflow"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        state.in_menu = true;
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        state.in_menu = false;
        let _ = DestroyMenu(menu);

        match cmd.0 as usize {
            MENU_SETTINGS => {
                state.active_typing = false;
                ACTIVE_TYPING_ATOMIC.store(false, Ordering::Relaxed);
                open_settings_window(hwnd, state.config.clone());
            }
            MENU_TOGGLE_BLUR => {
                state.config.blur_enabled = !state.config.blur_enabled;
                state.config.save();
                state.needs_redraw = true;
            }
            MENU_TOGGLE_TOPMOST => {
                state.config.always_on_top = !state.config.always_on_top;
                apply_z_order(hwnd, state.config.always_on_top);
                state.config.save();
            }
            MENU_RESTART_STORY => {
                state.engine.restart_story();
                sync_target_char(&state.engine);
                state.needs_redraw = true;
            }
            MENU_QUIT => {
                let _ = DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_CREATE => {
                let cs = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
                let state = &mut *(cs.lpCreateParams as *mut AppState);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);

                let dpi = GetDpiForWindow(hwnd) as f32;
                let dpi = if dpi > 0.0 { dpi } else { 96.0 };
                let mut rc = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rc);
                let w = (rc.right - rc.left).max(1) as u32;
                let h = (rc.bottom - rc.top).max(1) as u32;

                if let Ok(mut r) = Renderer::new(hwnd, w, h, dpi, state.config.font_size) {
                    let _ = r.render(hwnd, &mut state.engine, &state.config);
                    state.renderer = Some(r);
                }

                let icon = create_minimal_icon();
                if !icon.0.is_null() {
                    SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(icon.0 as isize));
                    SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(icon.0 as isize));
                }

                add_tray_icon(hwnd);
                let _ = RegisterHotKey(
                    hwnd,
                    HOTKEY_SUMMON,
                    MOD_CONTROL | MOD_SHIFT,
                    VK_SPACE.0 as u32,
                );
                if let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0)
                {
                    state.kb_hook = Some(hook);
                }
                if let Ok(mhook) = SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse_proc), None, 0) {
                    state.mouse_hook = Some(mhook);
                }

                apply_z_order(hwnd, state.config.always_on_top);
                SetTimer(hwnd, TIMER_FRAME, 16, None);
                LRESULT(0)
            }
            WM_WINDOWPOSCHANGING => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const AppState;
                if !ptr.is_null() {
                    let state = &*ptr;
                    if !state.config.always_on_top {
                        let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                        if (wp.flags & SWP_NOZORDER) == Default::default() {
                            wp.hwndInsertAfter = HWND_BOTTOM;
                        }
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SIZE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    let dpi = GetDpiForWindow(hwnd) as f32;
                    let dpi = if dpi > 0.0 { dpi } else { 96.0 };
                    if let Some(ref mut r) = state.renderer {
                        let _ = r.resize(hwnd, dpi);
                        state.needs_redraw = true;
                    }
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let suggested = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOACTIVATE,
                );
                LRESULT(0)
            }
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            WM_HOOK_CHAR => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if is_on_desktop(hwnd) {
                        state.active_typing = true;
                        ACTIVE_TYPING_ATOMIC.store(true, Ordering::Relaxed);
                        if let Some(ch) = char::from_u32(wparam.0 as u32) {
                            state.engine.on_char(ch);
                            sync_target_char(&state.engine);
                        }
                        state.needs_redraw = true;
                        if !state.animating {
                            state.animating = true;
                            state.last_tick = Instant::now();
                            SetTimer(hwnd, TIMER_FRAME, 16, None);
                        }
                        if let Some(ref mut r) = state.renderer {
                            let _ = r.render(hwnd, &mut state.engine, &state.config);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_HOOK_BACKSPACE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.engine.on_backspace();
                    sync_target_char(&state.engine);
                    state.needs_redraw = true;
                    if !state.animating {
                        state.animating = true;
                        SetTimer(hwnd, TIMER_FRAME, 16, None);
                    }
                }
                LRESULT(0)
            }
            WM_HOOK_CTRL_BACKSPACE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.engine.on_ctrl_backspace();
                    sync_target_char(&state.engine);
                    state.needs_redraw = true;
                    if !state.animating {
                        state.animating = true;
                        SetTimer(hwnd, TIMER_FRAME, 16, None);
                    }
                }
                LRESULT(0)
            }
            WM_HOOK_ESCAPE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.active_typing = false;
                    ACTIVE_TYPING_ATOMIC.store(false, Ordering::Relaxed);
                }
                LRESULT(0)
            }
            WM_HOOK_NEW_FLOW => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.engine.restart_story();
                    sync_target_char(&state.engine);
                    state.needs_redraw = true;
                    if !state.animating {
                        state.animating = true;
                        SetTimer(hwnd, TIMER_FRAME, 16, None);
                    }
                }
                LRESULT(0)
            }
            WM_HOOK_TOGGLE_BLUR => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.config.blur_enabled = !state.config.blur_enabled;
                    state.config.save();
                    state.needs_redraw = true;
                }
                LRESULT(0)
            }
            WM_HOOK_OPEN_SETTINGS => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    state.active_typing = false;
                    ACTIVE_TYPING_ATOMIC.store(false, Ordering::Relaxed);
                    open_settings_window(hwnd, state.config.clone());
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let mut rc = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut rc);
                    state.dragging = true;
                    state.drag_moved = false;
                    state.drag_start_cursor = pt;
                    state.drag_start_win = POINT {
                        x: rc.left,
                        y: rc.top,
                    };
                    state.active_typing = true;
                    ACTIVE_TYPING_ATOMIC.store(true, Ordering::Relaxed);
                    SetCapture(hwnd);
                    let _ = SetForegroundWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if state.dragging {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let dx = pt.x - state.drag_start_cursor.x;
                        let dy = pt.y - state.drag_start_cursor.y;
                        if dx.abs() > 3 || dy.abs() > 3 {
                            state.drag_moved = true;
                        }
                        if state.drag_moved {
                            let nx = state.drag_start_win.x + dx;
                            let ny = state.drag_start_win.y + dy;
                            let _ = SetWindowPos(
                                hwnd,
                                None,
                                nx,
                                ny,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                        }
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if state.dragging {
                        state.dragging = false;
                        let _ = ReleaseCapture();
                        if state.drag_moved {
                            let mut rc = RECT::default();
                            let _ = GetWindowRect(hwnd, &mut rc);
                            state.config.window_x = Some(rc.left);
                            state.config.window_y = Some(rc.top);
                            state.config.save();
                            if let Some(ref mut r) = state.renderer {
                                r.refresh_backdrop(hwnd);
                                state.needs_redraw = true;
                            }
                        }
                    }
                }
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    show_context_menu(hwnd, state);
                }
                LRESULT(0)
            }
            WM_TRAY_ICON => {
                let event = (lparam.0 & 0xFFFF) as u32;
                if event == WM_RBUTTONUP {
                    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                    if !ptr.is_null() {
                        let state = &mut *ptr;
                        show_context_menu(hwnd, state);
                    }
                } else if event == WM_LBUTTONDBLCLK {
                    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                    if !ptr.is_null() {
                        let state = &mut *ptr;
                        open_settings_window(hwnd, state.config.clone());
                    }
                }
                LRESULT(0)
            }
            WM_HOTKEY => {
                if wparam.0 as i32 == HOTKEY_SUMMON {
                    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                    if !ptr.is_null() {
                        let state = &mut *ptr;
                        if is_on_desktop(hwnd) {
                            state.active_typing = true;
                            ACTIVE_TYPING_ATOMIC.store(true, Ordering::Relaxed);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_KILLFOCUS => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if !state.in_menu {
                        state.active_typing = false;
                        ACTIVE_TYPING_ATOMIC.store(false, Ordering::Relaxed);
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => LRESULT(0),
            WM_SETTINGS_CHANGED => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if let Some(new_cfg) = current_settings_config() {
                        let top_changed = new_cfg.always_on_top != state.config.always_on_top;
                        state.config = new_cfg;
                        if top_changed {
                            apply_z_order(hwnd, state.config.always_on_top);
                        }
                        state.config.save();
                        state.needs_redraw = true;
                        if let Some(ref mut r) = state.renderer {
                            let _ = r.render(hwnd, &mut state.engine, &state.config);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_FRAME {
                    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                    if !ptr.is_null() {
                        let state = &mut *ptr;
                        let on_desktop = is_on_desktop(hwnd);

                        // Stop typing if user switched away to an app window
                        if state.active_typing && !on_desktop && !state.in_menu {
                            state.active_typing = false;
                            ACTIVE_TYPING_ATOMIC.store(false, Ordering::Relaxed);
                        }

                        // Keep pinned on desktop layer (above Progman/WorkerW, below all app windows)
                        if !state.config.always_on_top {
                            let _ = ShowWindow(hwnd, SW_SHOWNA);
                            let _ = SetWindowPos(
                                hwnd,
                                HWND_BOTTOM,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                        }

                        let now = Instant::now();
                        let dt = now.duration_since(state.last_tick).as_secs_f32();
                        state.last_tick = now;

                        if now.duration_since(state.last_backdrop_refresh).as_secs_f32() > 15.0 {
                            state.last_backdrop_refresh = now;
                            if let Some(ref mut r) = state.renderer {
                                r.refresh_backdrop(hwnd);
                                state.needs_redraw = true;
                            }
                        }

                        let still_anim = state.engine.tick(dt) || state.engine.display_wpm > 0.1;
                        if still_anim || state.needs_redraw {
                            state.needs_redraw = false;
                            if let Some(ref mut r) = state.renderer {
                                let _ = r.render(hwnd, &mut state.engine, &state.config);
                            }
                        }

                        if still_anim && !state.animating {
                            state.animating = true;
                            SetTimer(hwnd, TIMER_FRAME, 16, None);
                        } else if !still_anim && state.animating {
                            state.animating = false;
                            SetTimer(hwnd, TIMER_FRAME, 250, None);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = UnregisterHotKey(hwnd, HOTKEY_SUMMON);
                remove_tray_icon(hwnd);
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = Box::from_raw(ptr);
                    if let Some(hook) = state.kb_hook {
                        let _ = UnhookWindowsHookEx(hook);
                    }
                    if let Some(mhook) = state.mouse_hook {
                        let _ = UnhookWindowsHookEx(mhook);
                    }
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(state);
                }
                MAIN_HWND_RAW.store(0, Ordering::Relaxed);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
