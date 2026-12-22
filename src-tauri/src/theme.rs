use crate::config::load_config;
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use winreg::enums::*;
use winreg::RegKey;
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer, RegisterClassW,
    SetTimer, TranslateMessage, CS_HREDRAW, CS_VREDRAW, MSG, WM_DWMCOLORIZATIONCOLORCHANGED,
    WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_THEMECHANGED, WM_TIMER, WNDCLASSW, WS_POPUP,
};

#[derive(Clone, Serialize)]
pub struct SystemTheme {
    pub dark: bool,
    pub high_contrast: bool,
    pub accent: String,
    pub accent_text: String,
    pub bg: Option<String>,
    pub surface: Option<String>,
    pub surface_hover: Option<String>,
    pub inset: Option<String>,
    pub text: Option<String>,
    pub muted: Option<String>,
    pub border: Option<String>,
    pub border_strong: Option<String>,
    pub success: Option<String>,
    pub warn: Option<String>,
    pub danger: Option<String>,
    pub clean_user_temp: Option<String>,
    pub clean_recycle: Option<String>,
    pub clean_shader: Option<String>,
    pub clean_windows_temp: Option<String>,
    pub clean_windows_update: Option<String>,
    pub clean_dev: Option<String>,
    pub highlight: Option<String>,
    pub highlight_text: Option<String>,
}

static THEME_APP: Mutex<Option<AppHandle>> = Mutex::new(None);
static LAST_THEME: Mutex<String> = Mutex::new(String::new());

pub fn get_system_theme() -> SystemTheme {
    let cfg = load_config();
    let high_contrast = high_contrast_enabled();
    let dark = if high_contrast {
        sys_color_luma(5) < 140.0
    } else {
        match cfg.theme_mode.as_str() {
            "light" => false,
            "dark" => true,
            _ => !apps_use_light_theme(),
        }
    };

    if high_contrast {
        let bg = sys_color_hex(5);
        let text = sys_color_hex(8);
        let accent = sys_color_hex(13);
        let accent_text = sys_color_hex(14);
        let surface = sys_color_hex(15);
        return SystemTheme {
            dark,
            high_contrast,
            accent: accent.clone(),
            accent_text: accent_text.clone(),
            bg: Some(bg.clone()),
            surface: Some(surface.clone()),
            surface_hover: Some(surface.clone()),
            inset: Some(bg),
            text: Some(text.clone()),
            muted: Some(sys_color_hex(17)),
            border: Some(text.clone()),
            border_strong: Some(text.clone()),
            success: Some(text.clone()),
            warn: Some(text.clone()),
            danger: Some(text.clone()),
            clean_user_temp: Some(accent.clone()),
            clean_recycle: Some(text.clone()),
            clean_shader: Some(sys_color_hex(17)),
            clean_windows_temp: Some(accent.clone()),
            clean_windows_update: Some(text.clone()),
            clean_dev: Some(text),
            highlight: Some(accent),
            highlight_text: Some(accent_text),
        };
    }

    let accent = resolve_accent(dark, &cfg.color_mode, &cfg.custom_accent);
    let palette = if dark { dark_palette() } else { light_palette() };
    SystemTheme {
        dark,
        high_contrast,
        accent: rgb_hex(accent),
        accent_text: contrast_text(accent),
        bg: Some(palette.bg.into()),
        surface: Some(palette.surface.into()),
        surface_hover: Some(palette.surface_hover.into()),
        inset: Some(palette.inset.into()),
        text: Some(palette.text.into()),
        muted: Some(palette.muted.into()),
        border: Some(palette.border.into()),
        border_strong: Some(palette.border_strong.into()),
        success: Some(palette.success.into()),
        warn: Some(palette.warn.into()),
        danger: Some(palette.danger.into()),
        clean_user_temp: Some(palette.clean_user_temp.into()),
        clean_recycle: Some(palette.clean_recycle.into()),
        clean_shader: Some(palette.clean_shader.into()),
        clean_windows_temp: Some(palette.clean_windows_temp.into()),
        clean_windows_update: Some(palette.clean_windows_update.into()),
        clean_dev: Some(palette.clean_dev.into()),
        highlight: None,
        highlight_text: None,
    }
}

pub fn watch_system_theme(app: AppHandle) {
    if let Ok(mut slot) = THEME_APP.lock() {
        *slot = Some(app.clone());
    }
    apply_theme_to_window(&app, &get_system_theme());
    std::thread::spawn(|| unsafe {
        let class_name = w!("PcCareThemeWatch");
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(theme_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            w!("PC Care theme watch"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        );
        if hwnd.0 == 0 {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

pub fn keep_dark_titlebar(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        apply_dark_titlebar(&window);
    }
}

pub fn apply_theme_to_window(app: &AppHandle, theme: &SystemTheme) {
    if let Some(window) = app.get_webview_window("main") {
        if let Some(color) = theme.bg.as_deref().and_then(parse_hex_color) {
            let _ = window.set_background_color(Some(color));
        }
        apply_dark_titlebar(&window);
    }
}

fn apply_dark_titlebar(window: &tauri::WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(hwnd.0 as isize);
    let dark_mode = BOOL(1);
    let caption = 0x00202020u32;
    let text = 0x00FFFFFFu32;
    let border = 0x00202020u32;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_mode as *const _ as *const core::ffi::c_void,
            std::mem::size_of_val(&dark_mode) as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            &caption as *const _ as *const core::ffi::c_void,
            std::mem::size_of_val(&caption) as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TEXT_COLOR,
            &text as *const _ as *const core::ffi::c_void,
            std::mem::size_of_val(&text) as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border as *const _ as *const core::ffi::c_void,
            std::mem::size_of_val(&border) as u32,
        );
    }
}

fn notify_theme_changed() {
    let theme = get_system_theme();
    let fingerprint = theme_fingerprint(&theme);
    if let Ok(mut last) = LAST_THEME.lock() {
        if *last == fingerprint {
            return;
        }
        *last = fingerprint;
    }
    let app = THEME_APP.lock().ok().and_then(|slot| slot.clone());
    if let Some(app) = app {
        apply_theme_to_window(&app, &theme);
        let _ = app.emit("system-theme-changed", theme);
    }
}

fn theme_fingerprint(theme: &SystemTheme) -> String {
    format!(
        "{}:{}:{}:{}:{}:{}:{}",
        theme.dark,
        theme.high_contrast,
        theme.accent,
        theme.bg.as_deref().unwrap_or(""),
        theme.surface.as_deref().unwrap_or(""),
        theme.text.as_deref().unwrap_or(""),
        theme.border.as_deref().unwrap_or("")
    )
}

unsafe extern "system" fn theme_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
            let _ = SetTimer(hwnd, 1, 40, None);
            LRESULT(0)
        }
        WM_TIMER => {
            let _ = KillTimer(hwnd, 1);
            notify_theme_changed();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct Palette {
    bg: &'static str,
    surface: &'static str,
    surface_hover: &'static str,
    inset: &'static str,
    border: &'static str,
    border_strong: &'static str,
    text: &'static str,
    muted: &'static str,
    success: &'static str,
    warn: &'static str,
    danger: &'static str,
    clean_user_temp: &'static str,
    clean_recycle: &'static str,
    clean_shader: &'static str,
    clean_windows_temp: &'static str,
    clean_windows_update: &'static str,
    clean_dev: &'static str,
}

fn dark_palette() -> Palette {
    Palette {
        bg: "#202020",
        surface: "#2b2b2b",
        surface_hover: "#323232",
        inset: "#1a1a1a",
        border: "#3a3a3a",
        border_strong: "#5a5a5a",
        text: "#ffffff",
        muted: "#c5c5c5",
        success: "#6ccb5f",
        warn: "#fce100",
        danger: "#ff99a4",
        clean_user_temp: "#3d8fd1",
        clean_recycle: "#ffe566",
        clean_shader: "#e69f00",
        clean_windows_temp: "#e0b0d8",
        clean_windows_update: "#ff8a65",
        clean_dev: "#f8fafc",
    }
}

fn light_palette() -> Palette {
    Palette {
        bg: "#f3f3f3",
        surface: "#fbfbfb",
        surface_hover: "#f0f0f0",
        inset: "#ffffff",
        border: "#e5e5e5",
        border_strong: "#c8c8c8",
        text: "#1a1a1a",
        muted: "#5d5d5d",
        success: "#0f7b0f",
        warn: "#9d5d00",
        danger: "#c42b1c",
        clean_user_temp: "#0072b2",
        clean_recycle: "#e69f00",
        clean_shader: "#d55e00",
        clean_windows_temp: "#cc79a7",
        clean_windows_update: "#56b4e9",
        clean_dev: "#1f2937",
    }
}

fn apps_use_light_theme() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    hkcu.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .ok()
        .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme").ok())
        .map(|value| value != 0)
        .unwrap_or(false)
}

fn high_contrast_enabled() -> bool {
    #[repr(C)]
    struct HighContrastW {
        cb_size: u32,
        flags: u32,
        default_scheme: *mut u16,
    }

    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            pv: *mut HighContrastW,
            win_ini: u32,
        ) -> i32;
    }

    const SPI_GETHIGHCONTRAST: u32 = 0x0042;
    const HCF_HIGHCONTRASTON: u32 = 0x0001;

    let mut info = HighContrastW {
        cb_size: std::mem::size_of::<HighContrastW>() as u32,
        flags: 0,
        default_scheme: std::ptr::null_mut(),
    };
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cb_size,
            &mut info,
            0,
        )
    };
    ok != 0 && (info.flags & HCF_HIGHCONTRASTON) != 0
}

fn resolve_accent(dark: bool, color_mode: &str, custom_accent: &str) -> [u8; 3] {
    if color_mode == "custom" {
        if let Some(color) = parse_hex_rgb(custom_accent) {
            return color;
        }
    }
    windows_accent(dark)
}

fn windows_accent(dark: bool) -> [u8; 3] {
    let palette = accent_palette();
    if dark { palette[0] } else { palette[3] }
}

fn parse_hex_rgb(value: &str) -> Option<[u8; 3]> {
    let hex = value.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

fn accent_palette() -> [[u8; 3]; 7] {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent")
    {
        if let Ok(raw) = key.get_raw_value("AccentPalette") {
            let bytes = raw.bytes;
            if bytes.len() >= 28 {
                let mut palette = [[0u8; 3]; 7];
                for (i, slot) in palette.iter_mut().enumerate() {
                    let o = i * 4;
                    *slot = [bytes[o], bytes[o + 1], bytes[o + 2]];
                }
                return palette;
            }
        }
    }

    let accent = dwm_accent().unwrap_or([0, 120, 215]);
    [accent; 7]
}

fn dwm_accent() -> Option<[u8; 3]> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let value = hkcu
        .open_subkey("Software\\Microsoft\\Windows\\DWM")
        .ok()?
        .get_value::<u32, _>("AccentColor")
        .ok()?;
    Some([
        (value & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        ((value >> 16) & 0xFF) as u8,
    ])
}

fn sys_color_hex(index: i32) -> String {
    rgb_hex(sys_color(index))
}

fn sys_color_luma(index: i32) -> f32 {
    let [r, g, b] = sys_color(index);
    0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32
}

fn sys_color(index: i32) -> [u8; 3] {
    #[link(name = "user32")]
    extern "system" {
        fn GetSysColor(index: i32) -> u32;
    }
    let value = unsafe { GetSysColor(index) };
    [
        (value & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        ((value >> 16) & 0xFF) as u8,
    ]
}

fn contrast_text(color: [u8; 3]) -> String {
    if relative_luminance(color) > 0.45 {
        "#000000".into()
    } else {
        "#ffffff".into()
    }
}

fn relative_luminance(color: [u8; 3]) -> f32 {
    fn channel(value: u8) -> f32 {
        let c = value as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color[0]) + 0.7152 * channel(color[1]) + 0.0722 * channel(color[2])
}

fn rgb_hex(color: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
}

fn parse_hex_color(value: &str) -> Option<tauri::window::Color> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(tauri::window::Color(r, g, b, 255))
}
