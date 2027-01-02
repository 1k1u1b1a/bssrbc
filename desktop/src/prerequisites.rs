use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_ICONWARNING};

fn popup(text: &str, icon: u32) {
    let msg: Vec<_> = text.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            msg.as_ptr(),
            windows_sys::w!("RBC Macro - Setup"),
            icon,
        );
    }
}

pub fn error(text: &str) {
    popup(text, MB_ICONERROR);
}

fn english_ocr() -> bool {
    use windows::{core::HSTRING, Globalization::Language, Media::Ocr::OcrEngine};
    #[link(name = "runtimeobject")]
    extern "system" {
        fn RoInitialize(mode: u32) -> i32;
    }
    if unsafe { RoInitialize(0) } < 0 {
        return false;
    }
    Language::CreateLanguage(&HSTRING::from("en-US"))
        .and_then(|lang| OcrEngine::TryCreateFromLanguage(&lang))
        .is_ok()
}

fn player() -> bool {
    use std::os::windows::ffi::OsStringExt;
    #[link(name = "shlwapi")]
    extern "system" {
        fn AssocQueryStringW(
            flags: u32,
            kind: i32,
            protocol: *const u16,
            extra: *const u16,
            out: *mut u16,
            size: *mut u32,
        ) -> i32;
    }
    if crate::roblox::existing_player().is_some() {
        return true;
    }
    ["roblox", "roblox-player"].iter().any(|name| {
        let protocol: Vec<_> = name.encode_utf16().chain([0]).collect();
        let mut buf = vec![0; 32768];
        let mut len = buf.len() as u32;
        let hr = unsafe {
            AssocQueryStringW(
                4096,
                2,
                protocol.as_ptr(),
                std::ptr::null(),
                buf.as_mut_ptr(),
                &mut len,
            )
        };
        hr == 0
            && len > 1
            && std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..len as usize - 1]))
                .is_file()
    })
}

fn instructions(web: bool, ocr: bool, roblox: bool) -> Vec<&'static str> {
    let mut items = Vec::new();
    if !web {
        items.push("Install Microsoft Edge WebView2 Runtime (Evergreen).\nhttps://developer.microsoft.com/microsoft-edge/webview2/");
    }
    if !ocr {
        items.push("Install English (United States) OCR in Windows Settings > Time & language > Language & region > English (United States) > Language options. Install Basic typing and the OCR language feature.");
    }
    if !roblox {
        items.push("Roblox Player was not detected. Install it or open Roblox before running the macro.\nhttps://www.roblox.com/download");
    }
    items
}

pub fn check() -> bool {
    let web = wry::webview_version().is_ok_and(|s| !s.is_empty());
    let ocr = english_ocr();
    let missing = instructions(web, ocr, player());
    if !missing.is_empty() {
        popup(
            &format!(
                "{}\n\nReopen RBC Macro after installation.",
                missing.join("\n\n")
            ),
            MB_ICONWARNING,
        );
    }
    web
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_missing_components_are_listed() {
        assert!(instructions(true, true, true).is_empty());
        assert_eq!(instructions(false, false, false).len(), 3);
        assert!(instructions(false, true, true)[0].contains("WebView2"));
        assert!(instructions(true, false, true)[0].contains("OCR"));
        assert!(instructions(true, true, false)[0].contains("Roblox Player"));
    }
    #[test]
    #[ignore = "requires installed Windows components"]
    fn installed_components() {
        assert!(wry::webview_version().is_ok());
        assert!(english_ocr());
        assert!(player());
    }
}
