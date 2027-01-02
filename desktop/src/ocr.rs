use serde::Serialize;
use windows::{
    core::HSTRING,
    Globalization::Language,
    Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED},
};

#[derive(Debug, Clone, Serialize)]
pub struct OcrWord {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct OcrLine {
    pub text: String,
    pub words: Vec<OcrWord>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OcrResult {
    pub text: String,
    pub lines: Vec<OcrLine>,
}

pub fn init_thread_com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

pub struct WinOcr {
    engine: OcrEngine,
}

impl WinOcr {
    pub fn new() -> Result<Self, String> {
        init_thread_com();

        if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
            return Ok(Self { engine });
        }

        let lang = Language::CreateLanguage(&HSTRING::from("en-US"))
            .map_err(|e| format!("Failed to create en-US language: {e}"))?;
        let engine = OcrEngine::TryCreateFromLanguage(&lang)
            .map_err(|e| format!("Failed to create Windows OCR engine: {e}"))?;

        Ok(Self { engine })
    }

    pub fn recognize_bgra(
        &self,
        bgra: &[u8],
        width: u32,
        height: u32,
    ) -> Result<OcrResult, String> {
        if width == 0 || height == 0 {
            return Err("OCR image dimensions must be non-zero".into());
        }
        let expected = (width as usize) * (height as usize) * 4;
        if bgra.len() < expected {
            return Err(format!(
                "OCR buffer too small: got {}, expected {}",
                bgra.len(),
                expected
            ));
        }

        let writer = DataWriter::new().map_err(|e| format!("DataWriter::new failed: {e}"))?;
        writer
            .WriteBytes(&bgra[..expected])
            .map_err(|e| format!("WriteBytes failed: {e}"))?;
        let buffer = writer
            .DetachBuffer()
            .map_err(|e| format!("DetachBuffer failed: {e}"))?;

        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &buffer,
            BitmapPixelFormat::Bgra8,
            width as i32,
            height as i32,
            BitmapAlphaMode::Premultiplied,
        )
        .map_err(|e| format!("SoftwareBitmap creation failed: {e}"))?;

        let ocr_result = self
            .engine
            .RecognizeAsync(&bitmap)
            .map_err(|e| format!("RecognizeAsync failed: {e}"))?
            .get()
            .map_err(|e| format!("RecognizeAsync.get failed: {e}"))?;

        let full_text = ocr_result
            .Text()
            .map_err(|e| format!("OcrResult.Text failed: {e}"))?
            .to_string_lossy();

        let mut lines = Vec::new();
        if let Ok(line_list) = ocr_result.Lines() {
            let count = line_list.Size().unwrap_or(0);
            for i in 0..count {
                if let Ok(line) = line_list.GetAt(i) {
                    let line_text = line.Text().map(|s| s.to_string_lossy()).unwrap_or_default();
                    let mut words = Vec::new();
                    if let Ok(word_list) = line.Words() {
                        let wcount = word_list.Size().unwrap_or(0);
                        for j in 0..wcount {
                            if let Ok(word) = word_list.GetAt(j) {
                                let wtext =
                                    word.Text().map(|s| s.to_string_lossy()).unwrap_or_default();
                                let rect = word.BoundingRect().unwrap_or_default();
                                words.push(OcrWord {
                                    text: wtext,
                                    x: rect.X,
                                    y: rect.Y,
                                    width: rect.Width,
                                    height: rect.Height,
                                });
                            }
                        }
                    }
                    lines.push(OcrLine {
                        text: line_text,
                        words,
                    });
                }
            }
        }

        Ok(OcrResult {
            text: full_text,
            lines,
        })
    }
}

pub(crate) fn ocr_fold_word(word: &str) -> String {
    word.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| match c.to_ascii_lowercase() {
            '0' => 'o',
            '1' => 'l',
            '5' => 's',
            '8' => 'b',
            'i' | 'l' | 't' => 'l',
            'a' | 'e' | 'o' | 'u' => 'o',
            other => other,
        })
        .collect()
}

pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j + 1] + 1)
                .min(cur[j] + 1)
                .min(prev[j] + usize::from(ca != cb));
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

pub fn upscale_bgra(src: &[u8], width: u32, height: u32, scale: u32) -> (Vec<u8>, u32, u32) {
    if scale <= 1 {
        return (src.to_vec(), width, height);
    }
    let nw = width * scale;
    let nh = height * scale;
    let mut dst = vec![0u8; (nw as usize) * (nh as usize) * 4];
    for y in 0..nh {
        let sy = y / scale;
        for x in 0..nw {
            let sx = x / scale;
            let si = ((sy * width + sx) as usize) * 4;
            let di = ((y * nw + x) as usize) * 4;
            dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    (dst, nw, nh)
}
