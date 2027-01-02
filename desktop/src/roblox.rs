use std::mem::size_of;

use serde::Serialize;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM, POINT, RECT},
    Graphics::Gdi::{
        BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
        GetDC, GetDIBits, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
    },
    UI::Input::KeyboardAndMouse::SetFocus,
    UI::WindowsAndMessaging::{
        BringWindowToTop, EnumWindows, GetClientRect, GetForegroundWindow, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow,
        SW_MAXIMIZE, SW_RESTORE, SW_SHOW,
    },
};

use crate::ocr::{upscale_bgra, OcrResult, WinOcr};

#[derive(Debug, Clone, Serialize)]
pub struct RobloxWindow {
    pub hwnd: isize,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub struct CapturedImage {
    pub bgra: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl CapturedImage {
    pub fn is_black(&self) -> bool {
        self.bgra
            .chunks_exact(4)
            .all(|p| p[0].max(p[1]).max(p[2]) < 8)
    }
}

fn is_player_path(path: &str) -> bool {
    path.rsplit('\\')
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("RobloxPlayerBeta.exe"))
}

fn player_process(pid: u32) -> bool {
    query_player(pid).unwrap_or(false)
}

fn query_player(pid: u32) -> Option<bool> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;
    }
    let path = String::from_utf16_lossy(&path[..len as usize]);
    Some(is_player_path(&path))
}

struct SearchState {
    found: Option<HWND>,
    minimized: Option<HWND>,
}

unsafe extern "system" fn enum_window_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let minimized = IsIconic(hwnd).as_bool();
    let mut rect = RECT::default();
    if !minimized
        && (GetClientRect(hwnd, &mut rect).is_err() || rect.right < 320 || rect.bottom < 180)
    {
        return BOOL(1);
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != 0 && player_process(pid) {
        let state = &mut *(lparam.0 as *mut SearchState);
        if minimized {
            state.minimized.get_or_insert(hwnd);
        } else {
            state.found = Some(hwnd);
            return BOOL(0);
        }
    }
    BOOL(1)
}

fn player_windows() -> SearchState {
    let mut state = SearchState {
        found: None,
        minimized: None,
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_window_cb),
            LPARAM(&mut state as *mut SearchState as isize),
        );
    }
    state
}

pub fn existing_player() -> Option<isize> {
    let state = player_windows();
    state.found.or(state.minimized).map(|h| h.0 as isize)
}

pub fn find_roblox_window() -> Option<RobloxWindow> {
    let hwnd = player_windows().found?;

    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    let title = String::from_utf16_lossy(&buf[..len.max(0) as usize]);

    let mut rect = RECT::default();
    let mut origin = POINT { x: 0, y: 0 };
    unsafe {
        if GetClientRect(hwnd, &mut rect).is_err() {
            return None;
        }
        let _ = ClientToScreen(hwnd, &mut origin);
    }

    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return None;
    }

    Some(RobloxWindow {
        hwnd: hwnd.0 as isize,
        title,
        x: origin.x,
        y: origin.y,
        width,
        height,
    })
}

pub fn focus_roblox_window(hwnd: isize) -> bool {
    let target = HWND(hwnd as *mut _);
    unsafe {
        if IsIconic(target).as_bool() {
            let _ = ShowWindow(target, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        if fg == target {
            return true;
        }

        let cur_tid = GetCurrentThreadId();
        let fg_tid = if fg.0.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, None)
        };
        let target_tid = GetWindowThreadProcessId(target, None);
        let mut attached_fg = false;
        let mut attached_target = false;
        if fg_tid != 0 && fg_tid != cur_tid {
            attached_fg = AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        }
        if target_tid != 0 && target_tid != cur_tid && target_tid != fg_tid {
            attached_target = AttachThreadInput(cur_tid, target_tid, true).as_bool();
        }

        let _ = ShowWindow(target, SW_SHOW);
        let _ = BringWindowToTop(target);
        let _ = SetForegroundWindow(target);
        let _ = SetFocus(target);

        if attached_target {
            let _ = AttachThreadInput(cur_tid, target_tid, false);
        }
        if attached_fg {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
        GetForegroundWindow() == target
    }
}

fn is_1080p_monitor(width: i32, height: i32) -> bool {
    width == 1920 && height == 1080
}

fn is_1080p_client(width: i32, height: i32) -> bool {
    width == 1920 && (1000..=1080).contains(&height)
}

pub fn maximize_roblox_window(hwnd: isize) -> Option<(RobloxWindow, (i32, i32), bool, bool)> {
    let target = HWND(hwnd as *mut _);
    let (mon_w, mon_h) = unsafe {
        let hmon = MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut info).as_bool() {
            return None;
        }
        (
            info.rcMonitor.right - info.rcMonitor.left,
            info.rcMonitor.bottom - info.rcMonitor.top,
        )
    };
    let mut rect = RECT::default();
    let (cur_w, cur_h) = unsafe {
        if GetClientRect(target, &mut rect).is_ok() {
            (rect.right - rect.left, rect.bottom - rect.top)
        } else {
            (0, 0)
        }
    };
    let was_iconic = unsafe { IsIconic(target).as_bool() };
    let need_resize = was_iconic || !is_1080p_client(cur_w, cur_h);
    if need_resize {
        unsafe {
            if was_iconic {
                let _ = ShowWindow(target, SW_RESTORE);
            }
            let _ = ShowWindow(target, SW_MAXIMIZE);
        }
        std::thread::sleep(std::time::Duration::from_millis(180));
    }
    let _ = focus_roblox_window(hwnd);
    let win = find_roblox_window()?;
    let resized = need_resize && (win.width != cur_w || win.height != cur_h);
    Some((win, (mon_w, mon_h), is_1080p_monitor(mon_w, mon_h), resized))
}

pub fn capture_client_region(
    hwnd_raw: isize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Result<CapturedImage, String> {
    capture_pixels(hwnd_raw, width, height, Some((x, y)))
}

pub fn capture_window_client(
    hwnd_raw: isize,
    width: i32,
    height: i32,
) -> Result<CapturedImage, String> {
    capture_pixels(hwnd_raw, width, height, None)
}

pub fn is_foreground(hwnd_raw: isize) -> bool {
    let target = HWND(hwnd_raw as *mut _);
    unsafe { !IsIconic(target).as_bool() && GetForegroundWindow() == target }
}

pub fn crop_region(
    img: &CapturedImage,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Result<CapturedImage, String> {
    if width <= 0 || height <= 0 {
        return Err("Crop region must have positive width and height".into());
    }
    let sx = x.max(0) as u32;
    let sy = y.max(0) as u32;
    if sx >= img.width || sy >= img.height {
        return Err("Crop region is outside the captured image".into());
    }
    let cw = (width as u32).min(img.width - sx);
    let ch = (height as u32).min(img.height - sy);
    let mut bgra = Vec::with_capacity((cw as usize) * (ch as usize) * 4);
    for row in 0..ch {
        let start = (((sy + row) * img.width + sx) as usize) * 4;
        let end = start + (cw as usize) * 4;
        if end > img.bgra.len() {
            return Err("Source image buffer is shorter than expected".into());
        }
        bgra.extend_from_slice(&img.bgra[start..end]);
    }
    Ok(CapturedImage {
        bgra,
        width: cw,
        height: ch,
    })
}

pub fn capture_window_frame(rbx: &RobloxWindow) -> Result<CapturedImage, String> {
    let target = HWND(rbx.hwnd as *mut _);
    let mut rect = RECT::default();
    let (cw, ch) = unsafe {
        if IsIconic(target).as_bool() || GetClientRect(target, &mut rect).is_err() {
            return Err("Roblox window is minimized or unavailable".into());
        }
        (rect.right - rect.left, rect.bottom - rect.top)
    };
    if cw <= 0 || ch <= 0 {
        return Err("Roblox client area is empty".into());
    }
    let frame = capture_window_client(rbx.hwnd, cw, ch)?;
    if frame.is_black() {
        return Err("Direct window capture returned a black frame".into());
    }
    Ok(frame)
}

pub fn capture_window_region(
    rbx: &RobloxWindow,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Result<CapturedImage, String> {
    let frame = capture_window_frame(rbx)?;
    let cropped = crop_region(&frame, x, y, width, height)?;
    if cropped.is_black() {
        return Err("Direct window crop returned a black frame".into());
    }
    Ok(cropped)
}

pub fn capture_game_frame(rbx: &RobloxWindow) -> Result<CapturedImage, String> {
    let hwnd = HWND(rbx.hwnd as *mut _);
    let owner = || unsafe {
        let mut pid = 0;
        let mut bounds = RECT::default();
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (pid != 0
            && GetForegroundWindow() == hwnd
            && !IsIconic(hwnd).as_bool()
            && GetClientRect(hwnd, &mut bounds).is_ok()
            && bounds.right == rbx.width
            && bounds.bottom == rbx.height)
            .then_some(pid)
    };
    let pid = owner().ok_or("Roblox is not active or was resized")?;
    if !player_process(pid) {
        return Err("Not a Roblox game window".into());
    }
    let frame = capture_pixels(rbx.hwnd, rbx.width, rbx.height, None)?;
    if owner() != Some(pid) {
        return Err("Game window changed during capture".into());
    }
    Ok(frame)
}

fn capture_pixels(
    hwnd_raw: isize,
    width: i32,
    height: i32,
    desktop_offset: Option<(i32, i32)>,
) -> Result<CapturedImage, String> {
    if width <= 0 || height <= 0 {
        return Err("Capture region must have positive width and height".into());
    }

    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let source = if desktop_offset.is_some() {
            HWND::default()
        } else {
            hwnd
        };
        let src_dc = GetDC(source);
        if src_dc.is_invalid() {
            return Err("GetDC failed".into());
        }

        let mem_dc = CreateCompatibleDC(src_dc);
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(source, src_dc);
            return Err("CreateCompatibleDC failed".into());
        }

        let bmp = CreateCompatibleBitmap(src_dc, width, height);
        if bmp.is_invalid() {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(source, src_dc);
            return Err("CreateCompatibleBitmap failed".into());
        }

        let old_obj = SelectObject(mem_dc, bmp);
        let blt_ok = if let Some((x, y)) = desktop_offset {
            let mut origin = POINT { x, y };
            ClientToScreen(hwnd, &mut origin).as_bool()
                && BitBlt(
                    mem_dc, 0, 0, width, height, src_dc, origin.x, origin.y, SRCCOPY,
                )
                .is_ok()
        } else {
            use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS, PW_CLIENTONLY};
            const PW_RENDERFULLCONTENT: u32 = 2;
            PrintWindow(
                hwnd,
                mem_dc,
                PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | PW_RENDERFULLCONTENT),
            )
            .as_bool()
        };
        SelectObject(mem_dc, old_obj);

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
        let lines = if blt_ok {
            GetDIBits(
                mem_dc,
                bmp,
                0,
                height as u32,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(source, src_dc);

        if !blt_ok || lines != height {
            return Err("Failed to copy Roblox window pixels".into());
        }

        for px in bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }

        Ok(CapturedImage {
            bgra,
            width: width as u32,
            height: height as u32,
        })
    }
}

pub const BASE_WIDTH: f64 = 1920.0;
pub const BASE_HEIGHT: f64 = 1080.0;

pub const PLAYER_ANCHOR_X: f32 = 957.0 / 1920.0;
pub const PLAYER_ANCHOR_Y: f32 = 499.0 / 1009.0;

pub fn player_anchor(client_w: f32, client_h: f32) -> (f32, f32) {
    (client_w * PLAYER_ANCHOR_X, client_h * PLAYER_ANCHOR_Y)
}

pub fn scale_point_from_1080(client_w: i32, client_h: i32, x: i32, y: i32) -> (i32, i32) {
    let sx = (x as f64 / BASE_WIDTH) * (client_w as f64);
    let sy = (y as f64 / BASE_HEIGHT) * (client_h as f64);
    (sx.round() as i32, sy.round() as i32)
}

pub fn scale_rect_from_1080(
    client_w: i32,
    client_h: i32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> (i32, i32, i32, i32) {
    let (sx, sy) = scale_point_from_1080(client_w, client_h, x, y);
    let sw = ((width as f64 / BASE_WIDTH) * (client_w as f64))
        .round()
        .max(1.0) as i32;
    let sh = ((height as f64 / BASE_HEIGHT) * (client_h as f64))
        .round()
        .max(1.0) as i32;
    (sx, sy, sw, sh)
}

pub fn ocr_client_region(
    ocr: &WinOcr,
    hwnd: isize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    upscale: u32,
) -> Result<OcrResult, String> {
    let img = capture_client_region(hwnd, x, y, width, height)?;
    let (pixels, w, h) = upscale_bgra(&img.bgra, img.width, img.height, upscale);
    ocr.recognize_bgra(&pixels, w, h)
}

pub fn ocr_1080_region(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    upscale: u32,
) -> Result<OcrResult, String> {
    let (sx, sy, sw, sh) = scale_rect_from_1080(rbx.width, rbx.height, x, y, width, height);
    ocr_client_region(ocr, rbx.hwnd, sx, sy, sw, sh, upscale)
}

pub fn is_game_loaded(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    let loaded = |res: OcrResult| {
        let lower = res.text.to_ascii_lowercase();
        lower.contains("honey") || lower.contains("pollen")
    };
    ocr_1080_region(ocr, rbx, 600, 0, 720, 110, 2).is_ok_and(loaded)
        || top_center_ocr(ocr, rbx).is_ok_and(loaded)
}

pub fn top_center_ocr(ocr: &WinOcr, rbx: &RobloxWindow) -> Result<OcrResult, String> {
    let width = rbx.width.min(960);
    let height = rbx.height.min(185);
    ocr_client_region(ocr, rbx.hwnd, (rbx.width - width) / 2, 0, width, height, 3)
}

#[cfg(test)]
mod player_tests {
    #[test]
    #[ignore = "requires an open Roblox player in this Windows session"]
    fn finds_live_player() {
        let handle = super::existing_player().expect("No running player");
        if let Some(window) = super::find_roblox_window() {
            assert_eq!(handle, window.hwnd);
            println!("Detected visible player {}x{}", window.width, window.height);
        }
    }

    #[test]
    fn recognizes_player_independently_of_bootstrapper_or_window_title() {
        assert!(super::is_player_path(
            r"C:\Corestrap\Versions\v1\RobloxPlayerBeta.EXE"
        ));
        for other in [
            "Corestrap.exe",
            "RobloxCrashHandler.exe",
            "FakeRobloxPlayerBeta.exe",
            "chrome.exe",
        ] {
            assert!(!super::is_player_path(other));
        }
    }

    #[test]
    fn recognizes_1080p_monitor_and_client_sizes() {
        assert!(super::is_1080p_monitor(1920, 1080));
        assert!(!super::is_1080p_monitor(1366, 768));
        assert!(!super::is_1080p_monitor(2560, 1440));
        assert!(super::is_1080p_client(1920, 1080));
        assert!(super::is_1080p_client(1920, 1009));
        assert!(!super::is_1080p_client(1364, 697));
    }

    #[test]
    fn crop_region_extracts_clamped_bgra_pixels() {
        let mut bgra = Vec::with_capacity(4 * 3 * 4);
        for y in 0u8..3 {
            for x in 0u8..4 {
                bgra.extend_from_slice(&[x, y, x + y, 255]);
            }
        }
        let img = super::CapturedImage {
            bgra,
            width: 4,
            height: 3,
        };
        let crop = super::crop_region(&img, 2, 1, 10, 2).unwrap();
        assert_eq!((crop.width, crop.height), (2, 2));
        assert_eq!(
            crop.bgra,
            vec![2, 1, 3, 255, 3, 1, 4, 255, 2, 2, 4, 255, 3, 2, 5, 255,]
        );
        assert!(super::crop_region(&img, 4, 0, 1, 1).is_err());
        assert!(super::crop_region(&img, 0, 0, 0, 1).is_err());
    }
}
