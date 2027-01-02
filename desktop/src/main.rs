#![windows_subsystem = "windows"]

mod alts;
mod assets;
mod cactus_scan;
mod cogmower_watch;
mod config;
mod detector;
mod engine;
mod hotkeys;
mod input;
mod joiner;
mod monitor;
mod ocr;
mod overlay;
mod paths;
mod planters;
mod prerequisites;
mod quests;
mod rbc;
mod reports;
mod roblox;
mod robo_cycle;
mod session_log;
mod sprinkler_pixel;
mod target_match;
mod upgrades;

use std::{
    borrow::Cow,
    cell::RefCell,
    env, fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use engine::{EngineCommand, HostEvent, MacroEngine};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows},
    window::{Icon, Window, WindowBuilder},
};
use wry::{
    http::{Request, Response},
    WebView, WebViewBuilder,
};

const APP_NAME: &str = "RBC Macro";
const SCHEME: &str = "rbc";
const WINDOW_WIDTH: f64 = 720.0;
const WINDOW_HEIGHT: f64 = 490.0;

const BRIDGE_SCRIPT: &str = r#"
(() => {
  const listeners = new Set();
  window.__rbcEmit = (data) => {
    for (const listener of [...listeners]) {
      try { listener({ data }); } catch (error) { console.error(error); }
    }
  };
  const existing = window.chrome && window.chrome.webview;
  const nativePost =
    existing && typeof existing.postMessage === 'function'
      ? existing.postMessage.bind(existing)
      : null;
  const api = existing || {};
  api.postMessage = (message) => {
    try {
      const text = typeof message === 'string' ? message : JSON.stringify(message);
      if (nativePost) nativePost(text);
      else window.ipc.postMessage(text);
    } catch (error) {
      console.error('RBC bridge:', error);
    }
  };
  api.addEventListener = (type, listener) => {
    if (type === 'message' && typeof listener === 'function') listeners.add(listener);
  };
  api.removeEventListener = (type, listener) => {
    if (type === 'message') listeners.delete(listener);
  };
  try {
    window.chrome = window.chrome || {};
    window.chrome.webview = api;
  } catch (error) {
    Object.defineProperty(window, 'chrome', { value: { webview: api }, configurable: true });
  }
})();
"#;

const ERROR_PAGE: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>RBC Macro</title>
<style>
  body { margin: 0; height: 100vh; display: grid; place-items: center; background: #06080f;
         color: #eef2ff; font-family: 'Segoe UI', system-ui, sans-serif; }
  main { max-width: 560px; padding: 28px 32px; border: 1px solid rgba(255,255,255,.09);
         border-radius: 18px; background: #0e1322; }
  h1 { margin: 0 0 8px; font-size: 20px; }
  p { margin: 6px 0; color: #9aa6c0; font-size: 14px; line-height: 1.5; }
  code { color: #eef2ff; font-family: Consolas, monospace; }
</style></head>
<body><main>
  <h1>The UI build was not found</h1>
  <p>Run <code>npm run build</code> inside the source folder, then start the app again.</p>
  <p>Expected files in <code>dist/index.html</code> or in a <code>web/</code> folder next to the exe.</p>
</main></body></html>"#;

struct Config {
    dev_url: Option<String>,
    debug: bool,
}

#[cfg(debug_assertions)]
fn parse_config() -> Config {
    let args: Vec<String> = env::args().skip(1).collect();

    let mut dev_url = None;
    for index in 0..args.len() {
        if args[index].eq_ignore_ascii_case("--dev") && index + 1 < args.len() {
            dev_url = Some(args[index + 1].clone());
        }
    }

    let dev_url = dev_url.or_else(|| {
        env::var("RBC_WEBVIEW_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
    });

    let debug = args.iter().any(|arg| arg.eq_ignore_ascii_case("--debug"))
        || env::var("RBC_WEBVIEW_DEBUG")
            .map(|v| v == "1")
            .unwrap_or(false);

    Config { dev_url, debug }
}

#[cfg(not(debug_assertions))]
fn parse_config() -> Config {
    Config {
        dev_url: None,
        debug: false,
    }
}

fn respond(status: u16, content_type: &str, body: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("Cache-Control", "no-cache")
        .body(Cow::Owned(body))
        .unwrap_or_else(|_| Response::new(Cow::Owned(Vec::new())))
}

fn emit_host_event(holder: &Rc<RefCell<Option<WebView>>>, event: &HostEvent) {
    if let Some(webview) = holder.borrow().as_ref() {
        if let Ok(json) = serde_json::to_string(event) {
            let script = format!("window.__rbcEmit && window.__rbcEmit({json});");
            let _ = webview.evaluate_script(&script);
        }
    }
}

fn handle_message(
    body: &str,
    window: &Rc<Window>,
    holder: &Rc<RefCell<Option<WebView>>>,
    engine: &MacroEngine,
    logs: &session_log::SessionLog,
) {
    let Ok(message) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };

    let kind = message.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "window" => {
            let action = message.get("action").and_then(|v| v.as_str()).unwrap_or("");
            match action {
                "minimize" => window.set_minimized(true),
                "close" => std::process::exit(0),
                "drag" => {
                    let _ = window.drag_window();
                }
                _ => {}
            }
        }
        "ui" => {
            let config = config::load_config();
            report_log_error(holder, logs.set_enabled(config.save_log));
            engine.send(EngineCommand::Ready);
        }
        "openLogFolder" => {
            let result = logs.folder().and_then(|path| {
                if open_external(path) {
                    Ok(())
                } else {
                    Err(std::io::Error::other(
                        "File Explorer could not open the Logs folder.",
                    ))
                }
            });
            report_log_error(holder, result);
        }
        "alts"
            if matches!(
                message["action"].as_str(),
                Some(
                    "assign"
                        | "gumdropsSlot"
                        | "kick"
                        | "start"
                        | "stop"
                        | "pause"
                        | "connect"
                        | "disconnect"
                        | "discover"
                        | "approve"
                        | "deny"
                )
            ) =>
        {
            engine.send(EngineCommand::Link(message.clone()));
        }
        "discord" => {
            if let Ok(settings) = serde_json::from_value(message.clone()) {
                engine.send(EngineCommand::Discord(settings));
            }
        }
        "macro" => {
            let action = message.get("action").and_then(|v| v.as_str()).unwrap_or("");
            match action {
                "start" => engine.send(EngineCommand::Start(false)),
                "pause" => engine.send(EngineCommand::Pause),
                "stop" => engine.send(EngineCommand::Stop),
                _ => {}
            }
        }
        "driveTest" => match serde_json::from_value(message.clone()) {
            Ok(request) => engine.send(EngineCommand::TestDrive(request)),
            Err(_) => emit_host_event(
                holder,
                &HostEvent::DriveTestResult {
                    ok: false,
                    message: "Unknown drive test or color.".into(),
                },
            ),
        },
        "ocr" => {
            let action = message.get("action").and_then(|v| v.as_str()).unwrap_or("");
            if action == "test" {
                let target_str = message
                    .get("target")
                    .and_then(|v| v.as_str())
                    .unwrap_or("top_prompt");
                engine.send(EngineCommand::TestOcr(engine::OcrTestTarget::from_str(
                    target_str,
                )));
            }
        }
        "config" => {
            if let Some(cfg_val) = message.get("config") {
                if let Ok(cfg) = serde_json::from_value::<config::MacroConfig>(cfg_val.clone()) {
                    report_log_error(holder, logs.set_enabled(cfg.save_log));
                    engine.send(EngineCommand::UpdateConfig(cfg));
                }
            }
        }
        "plantersConfig" => {
            if let Some(state_val) = message.get("state") {
                if let Ok(state) =
                    serde_json::from_value::<planters::config::PlantersState>(state_val.clone())
                {
                    engine.send(EngineCommand::UpdatePlanters(state));
                }
            }
        }
        "plantersAction" => {
            engine.send(EngineCommand::PlantersAction(message.clone()));
        }
        "plantersRun" => {
            if message.get("action").and_then(|v| v.as_str()) == Some("readNectars") {
                engine.send(EngineCommand::ReadNectars);
            }
        }
        "preference" => {
            let key = message.get("key").and_then(|v| v.as_str()).unwrap_or("");
            if key == "alwaysOnTop" {
                if let Some(value) = message.get("value").and_then(|v| v.as_bool()) {
                    window.set_always_on_top(value);
                }
            }
        }
        "external" => match message.get("target").and_then(|v| v.as_str()).unwrap_or("") {
            "github" => {
                let _ = open_external("https://github.com/1k1u1b1a/bssrbc");
            }
            _ => {}
        },
        _ => {}
    }
}

fn report_log_error(holder: &Rc<RefCell<Option<WebView>>>, result: std::io::Result<()>) {
    if let Err(error) = result {
        emit_host_event(
            holder,
            &HostEvent::LogError {
                message: format!("Log folder error: {error}"),
            },
        );
    }
}

fn open_external(target: impl AsRef<std::ffi::OsStr>) -> bool {
    use std::{
        os::windows::ffi::OsStrExt,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let wide: Vec<u16> = target.as_ref().encode_wide().chain([0]).collect();
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            wide.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    result > 32
}

fn lock_profile(dir: &Path) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    fs::create_dir_all(dir)?;
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(dir.join("macro.lock"))
}

fn main() {
    use windows_sys::Win32::{
        Foundation::ERROR_SHARING_VIOLATION,
        UI::WindowsAndMessaging::{
            FindWindowW, IsIconic, MessageBoxW, SetForegroundWindow, ShowWindow, MB_ICONERROR,
            SW_RESTORE,
        },
    };
    let profile = env::var_os("LOCALAPPDATA")
        .map(|dir| PathBuf::from(dir).join("RBC-Macro-Source"))
        .unwrap_or_else(|| config::config_path().with_file_name("RBC-Macro-Source"));
    let _instance = match lock_profile(&profile) {
        Ok(file) => file,
        Err(error) => {
            let title = windows_sys::w!("RBC Macro");
            unsafe {
                if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) {
                    let hwnd = FindWindowW(std::ptr::null(), title);
                    if !hwnd.is_null() {
                        if IsIconic(hwnd) != 0 {
                            ShowWindow(hwnd, SW_RESTORE);
                        }
                        SetForegroundWindow(hwnd);
                    }
                } else {
                    let msg: Vec<_> = format!("Cannot lock the macro profile: {error}")
                        .encode_utf16()
                        .chain([0])
                        .collect();
                    MessageBoxW(std::ptr::null_mut(), msg.as_ptr(), title, MB_ICONERROR);
                }
            }
            return;
        }
    };
    if !prerequisites::check() {
        return;
    }
    let config = parse_config();

    let event_loop = EventLoopBuilder::<HostEvent>::with_user_event().build();
    let engine = Rc::new(MacroEngine::spawn(event_loop.create_proxy()));
    let window = Rc::new(
        WindowBuilder::new()
            .with_title(APP_NAME)
            .with_window_icon(
                Icon::from_resource(1, Some(tao::dpi::PhysicalSize::new(32, 32))).ok(),
            )
            .with_taskbar_icon(
                Icon::from_resource(1, Some(tao::dpi::PhysicalSize::new(64, 64))).ok(),
            )
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(WINDOW_WIDTH, WINDOW_HEIGHT))
            .with_resizable(false)
            .with_maximizable(false)
            .build(&event_loop)
            .expect("failed to create the app window"),
    );

    let holder: Rc<RefCell<Option<WebView>>> = Rc::new(RefCell::new(None));

    let ipc_window = Rc::clone(&window);
    let ipc_holder = Rc::clone(&holder);
    let ipc_engine = Rc::clone(&engine);
    let logs = Rc::new(session_log::SessionLog::new(
        config::config_path().with_file_name("Logs"),
    ));
    let ipc_logs = Rc::clone(&logs);

    let mut context = wry::WebContext::new(Some(profile.join("WebView2")));
    let mut builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_initialization_script(BRIDGE_SCRIPT)
        .with_devtools(config.debug)
        .with_ipc_handler(move |request: Request<String>| {
            handle_message(
                request.body(),
                &ipc_window,
                &ipc_holder,
                &ipc_engine,
                &ipc_logs,
            );
        });

    if let Some(url) = &config.dev_url {
        builder = builder.with_url(url.clone());
    } else {
        builder = builder
            .with_navigation_handler(|url| {
                url.starts_with("http://rbc.localhost/") || url.starts_with("rbc://localhost/")
            })
            .with_custom_protocol(
                SCHEME.to_string(),
                move |_webview_id, request: Request<Vec<u8>>| match assets::open_web(
                    request.uri().path(),
                ) {
                    Some((bytes, mime)) => respond(200, mime, bytes),
                    None if request.uri().path() == "/"
                        || request.uri().path() == "/index.html" =>
                    {
                        respond(
                            200,
                            "text/html; charset=utf-8",
                            ERROR_PAGE.as_bytes().to_vec(),
                        )
                    }
                    None => respond(404, "text/plain; charset=utf-8", b"Not found".to_vec()),
                },
            )
            .with_url(format!("{SCHEME}://localhost/index.html"));
    }

    let webview = match builder.build(&*window) {
        Ok(view) => view,
        Err(e) => {
            prerequisites::error(&format!("WebView2 could not start. Repair Microsoft Edge WebView2 Runtime and reopen RBC Macro.\n{e}"));
            return;
        }
    };
    let _ = webview.set_background_color((6, 8, 15, 255)).ok();
    *holder.borrow_mut() = Some(webview);

    #[cfg(debug_assertions)]
    if config.debug {
        if let Some(webview) = holder.borrow().as_ref() {
            webview.open_devtools();
        }
    }

    let state_holder = Rc::clone(&holder);

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
            | Event::WindowEvent {
                event: WindowEvent::Destroyed,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(host_event) => {
                if let HostEvent::Log { level, message } = &host_event {
                    report_log_error(&state_holder, logs.record(level, message));
                }
                emit_host_event(&state_holder, &host_event);
            }
            _ => {}
        }
    });
}

#[cfg(test)]
#[test]
fn one_macro_per_windows_profile() {
    let root = env::temp_dir().join(format!("rbc-lock-{}", std::process::id()));
    let other = root.join("other");
    let first = lock_profile(&root).unwrap();
    let err = lock_profile(&root).unwrap_err();
    assert_eq!(
        err.raw_os_error(),
        Some(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION as i32)
    );
    let second = lock_profile(&other).unwrap();
    drop(first);
    drop(lock_profile(&root).unwrap());
    drop(second);
    for dir in [other, root] {
        fs::remove_file(dir.join("macro.lock")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
