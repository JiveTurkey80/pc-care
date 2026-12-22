use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_ICON, SHGFI_SYSICONINDEX, SHIL_JUMBO,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

fn to_wide(value: &str) -> Vec<u16> {
    OsStr::new(value).encode_wide().chain(std::iter::once(0)).collect()
}

fn expand_env(value: &str) -> String {
    let wide = to_wide(value);
    let mut buf = vec![0u16; 1024];
    let written = unsafe { ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), Some(&mut buf)) };
    if written == 0 || written as usize > buf.len() {
        return value.to_string();
    }
    String::from_utf16_lossy(&buf[..written as usize - 1])
}

fn existing_file(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        Some(path.to_path_buf())
    } else {
        None
    }
}

fn looks_like_path(value: &str) -> bool {
    value.contains('\\') || value.contains('/') || value.contains('.')
}

pub fn guess_command_path(command: &str) -> Option<PathBuf> {
    let expanded = expand_env(command.trim());
    let text = expanded.trim();
    if text.is_empty() {
        return None;
    }

    if let Some(rest) = text.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            let candidate = PathBuf::from(rest[..end].trim());
            if looks_like_path(&candidate.to_string_lossy()) {
                return Some(candidate);
            }
        }
    }

    let whole = PathBuf::from(text);
    if existing_file(&whole).is_some() {
        return Some(whole);
    }

    let mut prefix = String::new();
    for (index, part) in text.split_whitespace().enumerate() {
        if index > 0 {
            prefix.push(' ');
        }
        prefix.push_str(part);
        let candidate = PathBuf::from(&prefix);
        if existing_file(&candidate).is_some() {
            return Some(candidate);
        }
    }

    if let Some(index) = text.to_ascii_lowercase().find(".exe") {
        let candidate = PathBuf::from(text[..index + 4].trim().trim_matches('"'));
        if looks_like_path(&candidate.to_string_lossy()) {
            return Some(candidate);
        }
    }

    let first = text.split_whitespace().next().unwrap_or(text);
    let candidate = PathBuf::from(first.trim_matches('"'));
    if looks_like_path(&candidate.to_string_lossy()) {
        Some(candidate)
    } else {
        None
    }
}

fn exe_name(value: &str) -> String {
    let trimmed = value.trim().trim_matches('"');
    let file = Path::new(trimmed)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| trimmed.to_string());
    if file.to_ascii_lowercase().ends_with(".exe") {
        file
    } else {
        format!("{file}.exe")
    }
}

fn find_named(root: &Path, file_name: &str, max_depth: usize) -> Option<PathBuf> {
    walkdir::WalkDir::new(root)
        .max_depth(max_depth)
        .into_iter()
        .flatten()
        .find(|entry| {
            entry.file_type().is_file()
                && entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(file_name)
        })
        .map(|entry| entry.path().to_path_buf())
}

fn find_nearby_exe(missing: &Path) -> Option<PathBuf> {
    let file_name = missing.file_name()?.to_string_lossy().to_string();
    let mut dir = missing.parent();
    let mut searched = 0usize;
    while let Some(current) = dir {
        if current.exists() {
            if let Some(found) = find_named(current, &file_name, 4) {
                return Some(found);
            }
            searched += 1;
            if searched >= 3 {
                break;
            }
        }
        dir = current.parent();
    }
    None
}

fn resolve_bare_exe(name: &str) -> Option<PathBuf> {
    let exe = exe_name(name);
    if exe.len() <= 4 {
        return None;
    }
    if let Ok(path) = std::env::var("PATH") {
        for dir in path.split(';') {
            let candidate = Path::new(dir).join(&exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let stem = exe.trim_end_matches(".exe").trim_end_matches(".EXE");
    let roots = [
        std::env::var_os("ProgramFiles"),
        std::env::var_os("ProgramFiles(x86)"),
        std::env::var_os("LOCALAPPDATA"),
    ];
    for root in roots.into_iter().flatten() {
        let candidate = PathBuf::from(root).join(stem).join(&exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn resolve_startup_target(command: &str, source: &str, raw_key: &str) -> Option<PathBuf> {
    if source.contains("Startup Folder") {
        let shortcut = PathBuf::from(raw_key);
        if shortcut.exists() {
            return Some(shortcut);
        }
    }
    if let Some(path) = guess_command_path(command) {
        if path.exists() {
            return Some(path);
        }
        if path.is_absolute() {
            if let Some(found) = find_nearby_exe(&path) {
                return Some(found);
            }
        }
    }
    let fallback = if command.trim().is_empty() {
        raw_key
    } else {
        command
    };
    resolve_bare_exe(fallback)
        .or_else(|| resolve_bare_exe(raw_key))
        .or_else(|| find_exe_for_entry(raw_key))
}

fn find_exe_for_entry(entry: &str) -> Option<PathBuf> {
    let needle = entry
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(entry)
        .trim()
        .to_ascii_lowercase();
    if needle.len() < 3 {
        return None;
    }
    let roots = [
        std::env::var_os("ProgramFiles"),
        std::env::var_os("ProgramFiles(x86)"),
        std::env::var_os("LOCALAPPDATA"),
    ];
    for root in roots.into_iter().flatten() {
        let root = PathBuf::from(root);
        let folders = walkdir::WalkDir::new(&root).max_depth(3).into_iter().flatten();
        for folder in folders {
            if !folder.file_type().is_dir() {
                continue;
            }
            let name = folder.file_name().to_string_lossy().to_ascii_lowercase();
            if name.contains(&needle) || needle.contains(&name) && name.len() >= 4 {
                if let Some(found) = first_app_exe(folder.path()) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn first_app_exe(dir: &Path) -> Option<PathBuf> {
    walkdir::WalkDir::new(dir)
        .max_depth(3)
        .into_iter()
        .flatten()
        .find(|entry| {
            if !entry.file_type().is_file() {
                return false;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            name.ends_with(".exe") && !name.starts_with("unins") && !name.contains("uninstall")
        })
        .map(|entry| entry.path().to_path_buf())
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 63) as usize] as char);
        out.push(TABLE[((triple >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn png_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    Some(out)
}

fn read_bitmap_bgra(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    handle: windows::Win32::Graphics::Gdi::HBITMAP,
    width: i32,
    height: i32,
) -> Option<Vec<u8>> {
    unsafe {
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let lines = GetDIBits(
            hdc,
            handle,
            0,
            height as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if lines == 0 {
            None
        } else {
            Some(pixels)
        }
    }
}

fn mask_pixel_transparent(pixel: &[u8]) -> bool {
    pixel[0] > 127 || pixel[1] > 127 || pixel[2] > 127
}

fn icon_to_png(icon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Vec<u8>> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).ok()?;
        let color = info.hbmColor;
        let mask = info.hbmMask;
        let bitmap_handle = if !color.is_invalid() { color } else { mask };
        if bitmap_handle.is_invalid() {
            if !color.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(color.0));
            }
            if !mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(mask.0));
            }
            return None;
        }

        let mut bitmap = BITMAP::default();
        let got = GetObjectW(
            HGDIOBJ(bitmap_handle.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bitmap as *mut _ as *mut _),
        );
        if got == 0 || bitmap.bmWidth <= 0 || bitmap.bmHeight <= 0 {
            if !color.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(color.0));
            }
            if !mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(mask.0));
            }
            return None;
        }

        let width = bitmap.bmWidth;
        let height = if color.is_invalid() {
            bitmap.bmHeight / 2
        } else {
            bitmap.bmHeight
        };
        if height <= 0 {
            if !color.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(color.0));
            }
            if !mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(mask.0));
            }
            return None;
        }

        let hdc = CreateCompatibleDC(None);
        if hdc.is_invalid() {
            if !color.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(color.0));
            }
            if !mask.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(mask.0));
            }
            return None;
        }

        let color_pixels = if !color.is_invalid() {
            read_bitmap_bgra(hdc, color, width, height)
        } else {
            None
        };
        let mask_pixels = if !mask.is_invalid() {
            read_bitmap_bgra(hdc, mask, width, height)
        } else {
            None
        };
        let _ = DeleteDC(hdc);
        if !color.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(color.0));
        }
        if !mask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(mask.0));
        }

        let color_pixels = color_pixels?;
        let has_alpha = color_pixels.chunks_exact(4).any(|pixel| pixel[3] != 0);
        let mut rgba = vec![0u8; color_pixels.len()];
        for (index, pixel) in color_pixels.chunks_exact(4).enumerate() {
            let out = index * 4;
            rgba[out] = pixel[2];
            rgba[out + 1] = pixel[1];
            rgba[out + 2] = pixel[0];
            rgba[out + 3] = if has_alpha {
                pixel[3]
            } else if let Some(mask_pixels) = mask_pixels.as_ref() {
                if mask_pixel_transparent(&mask_pixels[out..out + 4]) {
                    0
                } else {
                    255
                }
            } else {
                255
            };
        }
        let (crop_w, crop_h, cropped) = crop_to_content(width as u32, height as u32, &rgba);
        png_from_rgba(crop_w, crop_h, &cropped)
    }
}

fn crop_to_content(width: u32, height: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let w = width as usize;
    let h = height as usize;
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    for y in 0..h {
        for x in 0..w {
            if rgba[(y * w + x) * 4 + 3] > 16 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if max_x < min_x || max_y < min_y {
        return (width, height, rgba.to_vec());
    }

    let crop_w = max_x - min_x + 1;
    let crop_h = max_y - min_y + 1;
    if crop_w == w && crop_h == h {
        return (width, height, rgba.to_vec());
    }

    let mut cropped = vec![0u8; crop_w * crop_h * 4];
    for y in 0..crop_h {
        let src = ((min_y + y) * w + min_x) * 4;
        let dst = y * crop_w * 4;
        cropped[dst..dst + crop_w * 4].copy_from_slice(&rgba[src..src + crop_w * 4]);
    }
    (crop_w as u32, crop_h as u32, cropped)
}

fn extract_jumbo_icon(path: &Path) -> Option<HICON> {
    let wide = to_wide(&path.to_string_lossy());
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut info = SHFILEINFOW::default();
        let result = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        );
        if result == 0 {
            return None;
        }
        let image_list: IImageList = SHGetImageList(SHIL_JUMBO as i32).ok()?;
        image_list.GetIcon(info.iIcon, ILD_TRANSPARENT.0).ok()
    }
}

fn extract_default_icon(path: &Path) -> Option<HICON> {
    let wide = to_wide(&path.to_string_lossy());
    unsafe {
        let mut info = SHFILEINFOW::default();
        let result = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON,
        );
        if result == 0 || info.hIcon.is_invalid() {
            None
        } else {
            Some(info.hIcon)
        }
    }
}

pub fn icon_data_url_for_path(path: &Path) -> Option<String> {
    let icon = extract_jumbo_icon(path).or_else(|| extract_default_icon(path))?;
    unsafe {
        let png = icon_to_png(icon);
        let _ = DestroyIcon(icon);
        png.map(|bytes| format!("data:image/png;base64,{}", encode_base64(&bytes)))
    }
}

pub fn startup_icon(command: String, source: String, raw_key: String) -> Option<String> {
    let path = resolve_startup_target(&command, &source, &raw_key)?;
    icon_data_url_for_path(&path)
}

pub fn package_icon(name: String, id: String) -> Option<String> {
    if let Some(icon) = startup_icon(name.clone(), "HKCU Run".to_string(), id.clone()) {
        return Some(icon);
    }
    let leaf = id.rsplit('.').next().unwrap_or(id.as_str()).to_string();
    startup_icon(leaf, "HKCU Run".to_string(), name)
}
