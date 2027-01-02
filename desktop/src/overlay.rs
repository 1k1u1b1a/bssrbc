use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
            CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, FillRect, GetStockObject,
            GetTextExtentPoint32W, InvalidateRect, LineTo, MoveToEx, Rectangle, SelectObject,
            SetBkMode, SetTextColor, TextOutW, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
            DEFAULT_CHARSET, DEFAULT_PITCH, FF_SWISS, FW_BOLD, HOLLOW_BRUSH, OUT_DEFAULT_PRECIS,
            PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
            PostMessageW, PostQuitMessage, RegisterClassExW, SetLayeredWindowAttributes,
            SetWindowPos, ShowWindow, TranslateMessage, HWND_TOPMOST, LWA_COLORKEY, MSG,
            SWP_NOACTIVATE, SW_SHOWNOACTIVATE, WM_APP, WM_CLOSE, WM_DESTROY, WM_PAINT, WNDCLASSEXW,
            WS_EX_LAYERED, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
};

use crate::detector::{Detection, DetectionKind, YoloDetector};
use crate::roblox::{capture_client_region, capture_window_client, find_roblox_window};
use crate::sprinkler_pixel::{self, SprinklerMatch};

pub const OVERLAY_TITLE: &str = "RBC AI Detection Overlay";
pub const DEFAULT_CONFIDENCE: f32 = 0.30;

const WM_APP_UPDATE: u32 = WM_APP + 1;
const WM_APP_QUIT: u32 = WM_APP + 2;

const KEY_BLACK: COLORREF = COLORREF(0x00000000);
const PILL_BG: COLORREF = COLORREF(0x001B1616);
const PILL_BORDER: COLORREF = COLORREF(0x00463C38);
const BADGE_ACCENT: COLORREF = COLORREF(0x00A8FFB0);

#[derive(Clone, Default)]
pub struct CombatGuide {
    pub lines: Vec<((i32, i32), (i32, i32), u32)>,
    pub status: String,
}

pub struct CombatOverlay {
    _handle: OverlayHandle,
    state: Arc<Mutex<OverlayState>>,
}

impl CombatOverlay {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(OverlayState::default()));
        let handle = spawn_overlay_with(|_, _, _| Vec::new(), Some(state.clone()));
        Self {
            _handle: handle,
            state,
        }
    }

    pub fn present(
        &self,
        rbx: &crate::roblox::RobloxWindow,
        detections: &[Detection],
        guide: CombatGuide,
        captured: Instant,
    ) {
        if let Ok(mut state) = self.state.lock() {
            *state = OverlayState {
                detections: detections.to_vec(),
                guide: Some((captured, guide)),
                rbx_x: rbx.x,
                rbx_y: rbx.y,
                rbx_w: rbx.width,
                rbx_h: rbx.height,
                infer_ms: captured.elapsed().as_secs_f32() * 1000.,
                attached: true,
            };
        }
    }
}

#[derive(Default)]
struct OverlayState {
    guide: Option<(Instant, CombatGuide)>,
    detections: Vec<Detection>,
    rbx_x: i32,
    rbx_y: i32,
    rbx_w: i32,
    rbx_h: i32,
    infer_ms: f32,
    attached: bool,
}

thread_local! {
    static LOCAL_STATE: RefCell<Option<Arc<Mutex<OverlayState>>>> = const { RefCell::new(None) };
    static UI_FONT: RefCell<isize> = const { RefCell::new(0) };
}

fn fill_rect(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    color: COLORREF,
) {
    unsafe {
        let brush = CreateSolidBrush(color);
        let rc = RECT {
            left,
            top,
            right,
            bottom,
        };
        FillRect(hdc, &rc, brush);
        let _ = DeleteObject(brush);
    }
}

fn measure_text(hdc: windows::Win32::Graphics::Gdi::HDC, text: &[u16]) -> (i32, i32) {
    let mut size = SIZE::default();
    unsafe {
        let _ = GetTextExtentPoint32W(hdc, text, &mut size);
    }
    (size.cx, size.cy)
}

fn draw_pill(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    x: i32,
    y: i32,
    text: &str,
    fg: COLORREF,
    border: COLORREF,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let (tw, th) = measure_text(hdc, &wide);
    let pad_x = 6;
    let pad_y = 2;
    let left = x;
    let top = y;
    let right = left + tw + pad_x * 2;
    let bottom = top + th + pad_y * 2;

    fill_rect(hdc, left, top, right, bottom, PILL_BG);
    unsafe {
        let pen = CreatePen(PS_SOLID, 1, border);
        let old_pen = SelectObject(hdc, pen);
        let old_brush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
        let _ = Rectangle(hdc, left, top, right, bottom);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(pen);

        let _ = SetTextColor(hdc, fg);
        let _ = TextOutW(hdc, left + pad_x, top + pad_y, &wide);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_UPDATE => {
            let (x, y, w, h) = LOCAL_STATE.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .and_then(|arc| arc.lock().ok())
                    .map(|s| (s.rbx_x, s.rbx_y, s.rbx_w, s.rbx_h))
                    .unwrap_or((0, 0, 800, 600))
            });
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
            let _ = InvalidateRect(hwnd, None::<*const RECT>, false);
            LRESULT(0)
        }
        WM_APP_QUIT | WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let width = (ps.rcPaint.right - ps.rcPaint.left).max(1);
            let height = (ps.rcPaint.bottom - ps.rcPaint.top).max(1);

            let mem_dc = CreateCompatibleDC(hdc);
            let mem_bmp = CreateCompatibleBitmap(hdc, width, height);
            let old_bmp = SelectObject(mem_dc, mem_bmp);

            fill_rect(mem_dc, 0, 0, width, height, KEY_BLACK);

            let (detections, infer_ms, attached, guide) = LOCAL_STATE.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .and_then(|arc| arc.lock().ok())
                    .map(|s| {
                        (
                            s.detections.clone(),
                            s.infer_ms,
                            s.attached,
                            s.guide.clone(),
                        )
                    })
                    .unwrap_or_default()
            });

            let font_raw = UI_FONT.with(|cell| *cell.borrow());
            let old_font = if font_raw != 0 {
                SelectObject(
                    mem_dc,
                    windows::Win32::Graphics::Gdi::HGDIOBJ(font_raw as *mut _),
                )
            } else {
                Default::default()
            };
            let _ = SetBkMode(mem_dc, TRANSPARENT);
            let old_brush = SelectObject(mem_dc, GetStockObject(HOLLOW_BRUSH));

            let status_text = if attached {
                format!(
                    "RBC AI  ·  {} hit(s)  ·  {:.0} ms",
                    detections.len(),
                    infer_ms
                )
            } else {
                "RBC AI  ·  Waiting for Roblox...".to_string()
            };
            draw_pill(mem_dc, 14, 48, &status_text, BADGE_ACCENT, PILL_BORDER);

            if attached {
                let mut row_y = 74;
                for kind in DetectionKind::ALL {
                    let count = detections.iter().filter(|d| d.kind == kind).count();
                    if count > 0 {
                        let color = COLORREF(kind.colorref());
                        draw_pill(
                            mem_dc,
                            14,
                            row_y,
                            &format!("{}: {}", kind.label(), count),
                            color,
                            color,
                        );
                        row_y += 24;
                    }
                }
            }

            if let Some((_, guide)) = guide {
                draw_pill(mem_dc, 14, 22, &guide.status, BADGE_ACCENT, PILL_BORDER);
                for ((x, y), (xx, yy), color) in guide.lines {
                    let pen = CreatePen(PS_SOLID, 2, COLORREF(color));
                    let prev = SelectObject(mem_dc, pen);
                    let _ = MoveToEx(mem_dc, x - ps.rcPaint.left, y - ps.rcPaint.top, None);
                    let _ = LineTo(mem_dc, xx - ps.rcPaint.left, yy - ps.rcPaint.top);
                    SelectObject(mem_dc, prev);
                    let _ = DeleteObject(pen);
                }
            }

            for det in &detections {
                let color = COLORREF(det.kind.colorref());
                let pen = CreatePen(PS_SOLID, 3, color);
                let old_pen = SelectObject(mem_dc, pen);
                let _ = Rectangle(
                    mem_dc,
                    det.x - ps.rcPaint.left,
                    det.y - ps.rcPaint.top,
                    det.x + det.width - ps.rcPaint.left,
                    det.y + det.height - ps.rcPaint.top,
                );
                SelectObject(mem_dc, old_pen);
                let _ = DeleteObject(pen);

                let label = format!("{} {:.0}%", det.kind.label(), det.confidence * 100.0);
                let lx = (det.x - ps.rcPaint.left).max(2);
                let ly = (det.y - ps.rcPaint.top - 23).max(2);
                draw_pill(mem_dc, lx, ly, &label, color, color);
            }

            SelectObject(mem_dc, old_brush);
            if font_raw != 0 {
                SelectObject(mem_dc, old_font);
            }

            let _ = BitBlt(
                hdc,
                ps.rcPaint.left,
                ps.rcPaint.top,
                width,
                height,
                mem_dc,
                0,
                0,
                SRCCOPY,
            );

            SelectObject(mem_dc, old_bmp);
            let _ = DeleteObject(mem_bmp);
            let _ = DeleteDC(mem_dc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn spawn_sprinkler_overlay(log: Arc<dyn Fn(&str, String) + Send + Sync>) -> OverlayHandle {
    #[derive(Default)]
    struct SprinklerState {
        matches: Vec<SprinklerMatch>,
        rbx_x: i32,
        rbx_y: i32,
        rbx_w: i32,
        rbx_h: i32,
        scan_ms: f32,
        attached: bool,
    }

    thread_local! {
        static SPRINKLER_STATE: RefCell<Option<Arc<Mutex<SprinklerState>>>> = const { RefCell::new(None) };
        static SPRINKLER_FONT: RefCell<isize> = const { RefCell::new(0) };
    }

    const COLOR_ALIGNED: COLORREF = COLORREF(0x0080FF50);
    const COLOR_TARGET: COLORREF = COLORREF(0x0040B8FF);
    const COLOR_SECONDARY: COLORREF = COLORREF(0x00D0D0D0);

    unsafe extern "system" fn sprinkler_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_APP_UPDATE => {
                let (x, y, w, h) = SPRINKLER_STATE.with(|cell| {
                    cell.borrow()
                        .as_ref()
                        .and_then(|arc| arc.lock().ok())
                        .map(|s| (s.rbx_x, s.rbx_y, s.rbx_w, s.rbx_h))
                        .unwrap_or((0, 0, 800, 600))
                });
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
                let _ = InvalidateRect(hwnd, None::<*const RECT>, false);
                LRESULT(0)
            }
            WM_APP_QUIT | WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let width = (ps.rcPaint.right - ps.rcPaint.left).max(1);
                let height = (ps.rcPaint.bottom - ps.rcPaint.top).max(1);

                let mem_dc = CreateCompatibleDC(hdc);
                let mem_bmp = CreateCompatibleBitmap(hdc, width, height);
                let old_bmp = SelectObject(mem_dc, mem_bmp);
                fill_rect(mem_dc, 0, 0, width, height, KEY_BLACK);

                let (matches, scan_ms, attached, rbx_w, rbx_h) = SPRINKLER_STATE.with(|cell| {
                    cell.borrow()
                        .as_ref()
                        .and_then(|arc| arc.lock().ok())
                        .map(|s| (s.matches.clone(), s.scan_ms, s.attached, s.rbx_w, s.rbx_h))
                        .unwrap_or_default()
                });

                let font_raw = SPRINKLER_FONT.with(|cell| *cell.borrow());
                let old_font = if font_raw != 0 {
                    SelectObject(
                        mem_dc,
                        windows::Win32::Graphics::Gdi::HGDIOBJ(font_raw as *mut _),
                    )
                } else {
                    Default::default()
                };
                let _ = SetBkMode(mem_dc, TRANSPARENT);
                let old_brush = SelectObject(mem_dc, GetStockObject(HOLLOW_BRUSH));

                let ox = ps.rcPaint.left;
                let oy = ps.rcPaint.top;
                let status_text = if !attached {
                    "Sprinkler Pixel  ·  Waiting for Roblox...".to_string()
                } else if let Some(best) = matches.first() {
                    let state = if best.aligned {
                        "ALIGNED".to_string()
                    } else {
                        format!("move {}", best.keys)
                    };
                    format!(
                        "Sprinkler Pixel  ·  {} found  ·  {:.1} ms  ·  {}",
                        matches.len(),
                        scan_ms,
                        state
                    )
                } else {
                    format!("Sprinkler Pixel  ·  0 found  ·  {:.1} ms", scan_ms)
                };
                let status_color = if matches.first().is_some_and(|m| m.aligned) {
                    COLOR_ALIGNED
                } else if !matches.is_empty() {
                    COLOR_TARGET
                } else {
                    BADGE_ACCENT
                };
                draw_pill(mem_dc, 14, 48, &status_text, status_color, PILL_BORDER);

                if attached && rbx_w > 0 && rbx_h > 0 {
                    let ax = (rbx_w as f32 * sprinkler_pixel::ANCHOR_X).round() as i32 - ox;
                    let ay = (rbx_h as f32 * sprinkler_pixel::ANCHOR_Y).round() as i32 - oy;
                    let cross_color = if matches.first().is_some_and(|m| m.aligned) {
                        COLOR_ALIGNED
                    } else {
                        COLOR_TARGET
                    };

                    let pen = CreatePen(PS_SOLID, 2, cross_color);
                    let old_pen = SelectObject(mem_dc, pen);
                    if let Some(best) = matches.first() {
                        let tx = best.center_x.round() as i32 - ox;
                        let ty = best.center_y.round() as i32 - oy;
                        let _ = MoveToEx(mem_dc, ax, ay, None);
                        let _ = LineTo(mem_dc, tx, ty);
                    }
                    let _ = MoveToEx(mem_dc, ax - 10, ay, None);
                    let _ = LineTo(mem_dc, ax + 11, ay);
                    let _ = MoveToEx(mem_dc, ax, ay - 10, None);
                    let _ = LineTo(mem_dc, ax, ay + 11);
                    SelectObject(mem_dc, old_pen);
                    let _ = DeleteObject(pen);

                    for (idx, m) in matches.iter().enumerate() {
                        let color = if idx == 0 {
                            if m.aligned {
                                COLOR_ALIGNED
                            } else {
                                COLOR_TARGET
                            }
                        } else {
                            COLOR_SECONDARY
                        };
                        let box_pen = CreatePen(PS_SOLID, if idx == 0 { 3 } else { 2 }, color);
                        let old_p = SelectObject(mem_dc, box_pen);
                        let _ = Rectangle(
                            mem_dc,
                            m.x - ox,
                            m.y - oy,
                            m.x + m.width - ox,
                            m.y + m.height - oy,
                        );
                        SelectObject(mem_dc, old_p);
                        let _ = DeleteObject(box_pen);

                        let label = if idx == 0 && m.aligned {
                            format!("#{} {}px ALIGNED", idx + 1, m.pixels)
                        } else {
                            format!(
                                "#{} {}px ({:+.0},{:+.0}) {}",
                                idx + 1,
                                m.pixels,
                                m.offset_x,
                                m.offset_y,
                                m.keys
                            )
                        };
                        let lx = (m.x - ox).max(2);
                        let ly = (m.y - oy - 23).max(2);
                        draw_pill(mem_dc, lx, ly, &label, color, color);
                    }
                }

                SelectObject(mem_dc, old_brush);
                if font_raw != 0 {
                    SelectObject(mem_dc, old_font);
                }

                let _ = BitBlt(hdc, ox, oy, width, height, mem_dc, 0, 0, SRCCOPY);
                SelectObject(mem_dc, old_bmp);
                let _ = DeleteObject(mem_bmp);
                let _ = DeleteDC(mem_dc);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    let running = Arc::new(AtomicBool::new(true));
    let hwnd_slot = Arc::new(Mutex::new(0isize));
    let state = Arc::new(Mutex::new(SprinklerState {
        rbx_w: 800,
        rbx_h: 600,
        ..Default::default()
    }));

    let ui_running = Arc::clone(&running);
    let ui_hwnd = Arc::clone(&hwnd_slot);
    let ui_state = Arc::clone(&state);

    let ui_thread = thread::spawn(move || {
        let class_name = w!("RBC_SPRINKLER_OVERLAY");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(sprinkler_proc),
            lpszClassName: class_name,
            ..Default::default()
        };
        unsafe {
            RegisterClassExW(&wc);
        }

        let hwnd = match unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                class_name,
                w!("RBC Sprinkler Pixel Overlay"),
                WS_POPUP,
                0,
                0,
                800,
                600,
                None,
                None,
                None,
                None,
            )
        } {
            Ok(h) => h,
            Err(_) => {
                ui_running.store(false, Ordering::Release);
                log(
                    "WARN",
                    "Could not create Sprinkler Pixel overlay window.".into(),
                );
                return;
            }
        };

        let font = unsafe {
            CreateFontW(
                15,
                0,
                0,
                0,
                FW_BOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                CLEARTYPE_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                w!("Segoe UI"),
            )
        };
        SPRINKLER_FONT.with(|cell| *cell.borrow_mut() = font.0 as isize);
        SPRINKLER_STATE.with(|cell| *cell.borrow_mut() = Some(Arc::clone(&ui_state)));

        if let Ok(mut guard) = ui_hwnd.lock() {
            *guard = hwnd.0 as isize;
        }
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, KEY_BLACK, 255, LWA_COLORKEY);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }

        let bg_running = Arc::clone(&ui_running);
        let bg_state = Arc::clone(&ui_state);
        let hwnd_val = hwnd.0 as isize;

        let worker = thread::spawn(move || {
            while bg_running.load(Ordering::Acquire) {
                if let Some(rbx) = find_roblox_window() {
                    let frame = capture_window_client(rbx.hwnd, rbx.width, rbx.height)
                        .ok()
                        .filter(|img| !img.is_black());
                    if let Some(img) = frame {
                        let start = Instant::now();
                        let matches =
                            sprinkler_pixel::detect_sprinklers(&img.bgra, img.width, img.height);
                        let scan_ms = start.elapsed().as_secs_f32() * 1000.0;
                        if let Ok(mut guard) = bg_state.lock() {
                            guard.matches = matches;
                            guard.rbx_x = rbx.x;
                            guard.rbx_y = rbx.y;
                            guard.rbx_w = rbx.width;
                            guard.rbx_h = rbx.height;
                            guard.scan_ms = scan_ms;
                            guard.attached = true;
                        }
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_val as *mut _),
                                WM_APP_UPDATE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                } else {
                    if let Ok(mut guard) = bg_state.lock() {
                        guard.matches.clear();
                        guard.attached = false;
                    }
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_val as *mut _),
                            WM_APP_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                thread::sleep(Duration::from_millis(65));
            }
        });

        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        ui_running.store(false, Ordering::Release);
        let _ = worker.join();
        if let Ok(mut guard) = ui_hwnd.lock() {
            *guard = 0;
        }
        unsafe {
            if !font.is_invalid() {
                let _ = DeleteObject(font);
            }
        }
        SPRINKLER_FONT.with(|cell| *cell.borrow_mut() = 0);
        SPRINKLER_STATE.with(|cell| *cell.borrow_mut() = None);
        log("INFO", "Sprinkler Pixel overlay closed.".into());
    });

    OverlayHandle {
        running,
        hwnd: hwnd_slot,
        ui_thread: Some(ui_thread),
    }
}

pub fn spawn_haste_overlay(
    base_speed: f64,
    sample: Arc<
        dyn Fn(&crate::roblox::RobloxWindow) -> (f64, u32, bool, bool, bool, bool) + Send + Sync,
    >,
    log: Arc<dyn Fn(&str, String) + Send + Sync>,
) -> OverlayHandle {
    let running = Arc::new(AtomicBool::new(true));
    let worker_running = Arc::clone(&running);
    let hwnd_slot = Arc::new(Mutex::new(0isize));
    let ui_hwnd_slot = Arc::clone(&hwnd_slot);
    let text = Arc::new(Mutex::new((
        format!("Speed: {base_speed:.2} (base {base_speed:.2}) | Bear Morph: OFF"),
        "Haste: x0 | Coco: OFF | Haste+: OFF | Toxin: OFF".to_string(),
    )));
    let ui_text = Arc::clone(&text);

    let ui_thread = thread::spawn(move || {
        unsafe extern "system" fn haste_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            match msg {
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let mut rc = RECT::default();
                    let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
                    fill_rect(hdc, 0, 0, rc.right, rc.bottom, KEY_BLACK);
                    let (line1, line2) = HASTE_TEXT.with(|cell| {
                        cell.borrow()
                            .as_ref()
                            .and_then(|m| m.lock().ok())
                            .map(|g| (g.0.clone(), g.1.clone()))
                            .unwrap_or_default()
                    });
                    if !line1.is_empty() {
                        draw_pill(hdc, 6, 4, &line1, BADGE_ACCENT, PILL_BORDER);
                        draw_pill(hdc, 6, 30, &line2, COLORREF(0x00FFFFFF), PILL_BORDER);
                    }
                    let _ = EndPaint(hwnd, &mut ps);
                    LRESULT(0)
                }
                WM_APP_UPDATE => {
                    let _ = InvalidateRect(hwnd, None, false);
                    LRESULT(0)
                }
                WM_APP_QUIT | WM_CLOSE => {
                    let _ = DestroyWindow(hwnd);
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        thread_local! {
            static HASTE_TEXT: RefCell<Option<Arc<Mutex<(String, String)>>>> = const { RefCell::new(None) };
        }
        HASTE_TEXT.with(|cell| *cell.borrow_mut() = Some(Arc::clone(&ui_text)));
        let class_name = w!("RBC_HasteOverlayClass");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(haste_proc),
            lpszClassName: class_name,
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassExW(&wc);
        }
        let Ok(hwnd) = (unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TRANSPARENT,
                class_name,
                w!("RBC Haste Overlay"),
                WS_POPUP,
                40,
                160,
                460,
                64,
                None,
                None,
                None,
                None,
            )
        }) else {
            log("WARN", "Could not create Haste overlay window.".into());
            return;
        };
        let hwnd_val = hwnd.0 as isize;
        *ui_hwnd_slot.lock().unwrap() = hwnd_val;
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, KEY_BLACK, 255, LWA_COLORKEY);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let poll_running = Arc::clone(&worker_running);
        let poll_text = Arc::clone(&ui_text);
        let poller = thread::spawn(move || {
            while poll_running.load(Ordering::Acquire) {
                if let Some(rbx) = find_roblox_window() {
                    let (speed, haste, coconut, haste_plus, toxin, bear) = sample(&rbx);
                    let l1 = format!(
                        "Speed: {:.2}  (base {:.2}, {:.2}x) | Bear Morph: {}",
                        speed,
                        base_speed,
                        speed / base_speed.max(1.0),
                        if bear { "ON" } else { "OFF" }
                    );
                    let l2 = format!(
                        "Haste: x{} | Coco: {} | Haste+: {} | Toxin: {}",
                        haste,
                        if coconut { "ON" } else { "OFF" },
                        if haste_plus { "ON" } else { "OFF" },
                        if toxin { "ON" } else { "OFF" },
                    );
                    if let Ok(mut g) = poll_text.lock() {
                        *g = (l1, l2);
                    }
                    unsafe {
                        let h = HWND(hwnd_val as *mut _);
                        let _ = SetWindowPos(
                            h,
                            HWND_TOPMOST,
                            rbx.x + 12,
                            rbx.y + 130,
                            460,
                            64,
                            SWP_NOACTIVATE,
                        );
                        let _ = PostMessageW(h, WM_APP_UPDATE, WPARAM(0), LPARAM(0));
                    }
                }
                thread::sleep(Duration::from_millis(100));
            }
            unsafe {
                let _ = PostMessageW(HWND(hwnd_val as *mut _), WM_APP_QUIT, WPARAM(0), LPARAM(0));
            }
        });

        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        worker_running.store(false, Ordering::Release);
        let _ = poller.join();
        log("INFO", "Haste overlay closed.".into());
    });

    OverlayHandle {
        running,
        hwnd: hwnd_slot,
        ui_thread: Some(ui_thread),
    }
}

pub struct OverlayHandle {
    running: Arc<AtomicBool>,
    hwnd: Arc<Mutex<isize>>,
    ui_thread: Option<JoinHandle<()>>,
}

impl OverlayHandle {
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    pub fn stop(&mut self) {
        if !self.running.swap(false, Ordering::AcqRel) {
            return;
        }
        if let Ok(guard) = self.hwnd.lock() {
            if *guard != 0 {
                unsafe {
                    let _ = PostMessageW(HWND(*guard as *mut _), WM_APP_QUIT, WPARAM(0), LPARAM(0));
                }
            }
        }
        if let Some(handle) = self.ui_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for OverlayHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn spawn_overlay(detector: Arc<Mutex<YoloDetector>>, conf_thresh: f32) -> OverlayHandle {
    spawn_overlay_with(
        move |bgra, width, height| {
            detector
                .lock()
                .ok()
                .and_then(|mut d| d.detect(bgra, width, height, conf_thresh).ok())
                .unwrap_or_default()
        },
        None,
    )
}

pub fn spawn_target_overlay() -> OverlayHandle {
    spawn_overlay_with(crate::target_match::detect_targets, None)
}

fn spawn_overlay_with<F>(detect: F, external: Option<Arc<Mutex<OverlayState>>>) -> OverlayHandle
where
    F: Fn(&[u8], u32, u32) -> Vec<Detection> + Send + 'static,
{
    let running = Arc::new(AtomicBool::new(true));
    let hwnd_slot = Arc::new(Mutex::new(0isize));
    let combat = external.is_some();
    let state = external.unwrap_or_else(|| {
        Arc::new(Mutex::new(OverlayState {
            rbx_w: 800,
            rbx_h: 600,
            ..Default::default()
        }))
    });

    let ui_running = Arc::clone(&running);
    let ui_hwnd = Arc::clone(&hwnd_slot);
    let ui_state = Arc::clone(&state);

    let ui_thread = thread::spawn(move || {
        let class_name = w!("RBC_AI_OVERLAY");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            lpszClassName: class_name,
            ..Default::default()
        };
        unsafe {
            RegisterClassExW(&wc);
        }

        let hwnd = match unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                class_name,
                w!("RBC AI Detection Overlay"),
                WS_POPUP,
                0,
                0,
                800,
                600,
                None,
                None,
                None,
                None,
            )
        } {
            Ok(h) => h,
            Err(_) => {
                ui_running.store(false, Ordering::Release);
                return;
            }
        };

        let font = unsafe {
            CreateFontW(
                15,
                0,
                0,
                0,
                FW_BOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                CLEARTYPE_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                w!("Segoe UI"),
            )
        };
        UI_FONT.with(|cell| *cell.borrow_mut() = font.0 as isize);
        LOCAL_STATE.with(|cell| *cell.borrow_mut() = Some(Arc::clone(&ui_state)));

        if let Ok(mut guard) = ui_hwnd.lock() {
            *guard = hwnd.0 as isize;
        }

        if !ui_running.load(Ordering::Acquire) {
            unsafe {
                let _ = DestroyWindow(hwnd);
                let _ = DeleteObject(font);
            }
            return;
        }

        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, KEY_BLACK, 255, LWA_COLORKEY);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }

        let bg_running = Arc::clone(&ui_running);
        let bg_state = Arc::clone(&ui_state);
        let hwnd_val = hwnd.0 as isize;

        let worker = thread::spawn(move || {
            while bg_running.load(Ordering::Acquire) {
                if combat {
                    if let Ok(mut state) = bg_state.lock() {
                        if state
                            .guide
                            .as_ref()
                            .is_some_and(|(t, _)| t.elapsed() > Duration::from_millis(180))
                        {
                            *state = OverlayState::default();
                        }
                    }
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_val as *mut _),
                            WM_APP_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    thread::sleep(Duration::from_millis(32));
                    continue;
                }
                if let Some(rbx) = find_roblox_window() {
                    let frame = capture_window_client(rbx.hwnd, rbx.width, rbx.height)
                        .or_else(|_| capture_client_region(rbx.hwnd, 0, 0, rbx.width, rbx.height));

                    if let Ok(img) = frame {
                        let start = Instant::now();
                        let dets = detect(&img.bgra, img.width, img.height);
                        let infer_ms = start.elapsed().as_secs_f32() * 1000.0;

                        if let Ok(mut guard) = bg_state.lock() {
                            guard.detections = dets;
                            guard.rbx_x = rbx.x;
                            guard.rbx_y = rbx.y;
                            guard.rbx_w = rbx.width;
                            guard.rbx_h = rbx.height;
                            guard.infer_ms = infer_ms;
                            guard.attached = true;
                        }
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_val as *mut _),
                                WM_APP_UPDATE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                } else {
                    if let Ok(mut guard) = bg_state.lock() {
                        guard.detections.clear();
                        guard.attached = false;
                    }
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_val as *mut _),
                            WM_APP_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                thread::sleep(Duration::from_millis(65));
            }
        });

        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        ui_running.store(false, Ordering::Release);
        let _ = worker.join();
        if let Ok(mut guard) = ui_hwnd.lock() {
            *guard = 0;
        }
        unsafe {
            if !font.is_invalid() {
                let _ = DeleteObject(font);
            }
        }
        UI_FONT.with(|cell| *cell.borrow_mut() = 0);
        LOCAL_STATE.with(|cell| *cell.borrow_mut() = None);
    });

    OverlayHandle {
        running,
        hwnd: hwnd_slot,
        ui_thread: Some(ui_thread),
    }
}
