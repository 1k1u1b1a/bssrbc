use std::{fs, path::Path, sync::OnceLock};

use ort::{environment::Environment, session::Session, value::Tensor};

static SHARED_ENV: OnceLock<Environment> = OnceLock::new();

fn shared_env() -> Result<&'static Environment, String> {
    if let Some(env) = SHARED_ENV.get() {
        return Ok(env);
    }
    let env = ort::init()
        .build()
        .map_err(|e| format!("ORT init failed: {e}"))?;
    let _ = SHARED_ENV.set(env);
    SHARED_ENV
        .get()
        .ok_or_else(|| "ORT environment unavailable".to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DetectionKind {
    Cogmower = 0,
    Smiley = 1,
    Sprinkler = 2,
    TargetNeon = 3,
    TargetOrange = 4,
    Mechsquito = 5,
}

impl DetectionKind {
    pub const ALL: [DetectionKind; 6] = [
        Self::Cogmower,
        Self::Smiley,
        Self::Sprinkler,
        Self::TargetNeon,
        Self::TargetOrange,
        Self::Mechsquito,
    ];

    pub fn from_class_id(id: usize, num_classes: usize) -> Option<Self> {
        match (num_classes, id) {
            (3, 2) => Some(Self::Mechsquito),
            (2, 0) => Some(Self::Cogmower),
            (2, 1) => Some(Self::Sprinkler),
            (_, 0) => Some(Self::Cogmower),
            (_, 1) => Some(Self::Smiley),
            (_, 2) => Some(Self::Sprinkler),
            (_, 3) => Some(Self::TargetNeon),
            (_, 4) => Some(Self::TargetOrange),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Cogmower => "Cogmower",
            Self::Smiley => "Smiley",
            Self::Mechsquito => "Mechsquito",
            Self::Sprinkler => "Sprinkler",
            Self::TargetNeon => "Target_Neon",
            Self::TargetOrange => "Target_Orange",
        }
    }

    pub fn bgra_color(self) -> [u8; 4] {
        match self {
            Self::Cogmower => [60, 60, 255, 255],
            Self::Mechsquito => [231, 82, 245, 255],
            Self::Smiley => [0, 230, 255, 255],
            Self::Sprinkler => [255, 255, 0, 255],
            Self::TargetNeon => [80, 255, 80, 255],
            Self::TargetOrange => [0, 140, 255, 255],
        }
    }

    pub fn colorref(self) -> u32 {
        let [b, g, r, _] = self.bgra_color();
        ((b as u32) << 16) | ((g as u32) << 8) | (r as u32)
    }
}

#[derive(Debug, Clone)]
pub struct Detection {
    pub kind: DetectionKind,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub confidence: f32,
}

pub struct YoloDetector {
    session: Session,
    input_size: usize,
}

fn compatible_output(shape: &[i64], aerial: bool) -> bool {
    match shape {
        [1, 5, n] if aerial => *n > 0 && *n != 6,
        [1, n, 6] if !aerial => *n > 0,
        [1, 6 | 7 | 9, n] if !aerial => *n > 0,
        _ => false,
    }
}

impl YoloDetector {
    fn local(name: &str, aerial: bool) -> Result<Self, String> {
        let path = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("model")
            .join(name);
        let mut detector = Self::load(&path)?;
        let output = detector.session.outputs()[0]
            .dtype()
            .tensor_shape()
            .ok_or("Detector output must be a tensor")?;
        if !compatible_output(output, aerial) {
            return Err(format!("Incompatible {name} output: {output:?}"));
        }
        detector.detect(&[0; 4], 1, 1, 0.35)?;
        Ok(detector)
    }

    pub fn load_default() -> Result<Self, String> {
        Self::local("best.onnx", false)
    }

    pub fn load_aerial() -> Result<Self, String> {
        Self::local("aerial.onnx", true)
    }

    pub fn input_size(&self) -> usize {
        self.input_size
    }

    pub fn load_from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let env = shared_env()?;
        let session = Session::builder(env)
            .map_err(|e| format!("ORT Session::builder failed: {e}"))?
            .with_intra_threads(4)
            .map_err(|e| format!("ORT threads failed: {e}"))?
            .commit_from_memory(bytes)
            .map_err(|e| format!("Failed to initialize AI detector: {e}"))?;
        let [input] = session.inputs() else {
            return Err("Expected one input".into());
        };
        let shape = input
            .dtype()
            .tensor_shape()
            .ok_or("Expected tensor input")?;
        let [1, 3, h, w] = shape[..] else {
            return Err("Expected NCHW input".into());
        };
        if input.name() != "images"
            || h != w
            || !(32..=2048).contains(&h)
            || session.outputs().len() != 1
        {
            return Err("Incompatible detector interface".into());
        }
        let input_size = h as usize;
        Ok(Self {
            session,
            input_size,
        })
    }

    #[allow(dead_code)]
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes =
            fs::read(path).map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        Self::load_from_bytes(&bytes)
    }

    pub fn detect(
        &mut self,
        bgra: &[u8],
        width: u32,
        height: u32,
        conf_thresh: f32,
    ) -> Result<Vec<Detection>, String> {
        if width == 0 || height == 0 {
            return Ok(Vec::new());
        }

        let model_size = self.input_size;
        let (input_buf, scale, pad_x, pad_y) =
            letterbox_bgra_to_nchw(bgra, width, height, model_size);
        let tensor = Tensor::from_array(([1usize, 3, model_size, model_size], input_buf))
            .map_err(|e| format!("ORT tensor creation failed: {e}"))?;

        let outputs = self
            .session
            .run(ort::inputs!["images" => tensor])
            .map_err(|e| format!("ORT inference failed: {e}"))?;

        let (shape, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("ORT output extract failed: {e}"))?;

        if !data.iter().all(|v| v.is_finite()) {
            return Err("Invalid detector output values".into());
        }
        decode_predictions(
            &shape,
            data,
            width,
            height,
            scale,
            pad_x,
            pad_y,
            conf_thresh,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn decode_predictions(
    shape: &[i64],
    data: &[f32],
    width: u32,
    height: u32,
    scale: f32,
    pad_x: f32,
    pad_y: f32,
    threshold: f32,
) -> Result<Vec<Detection>, String> {
    let [1, rows, cols] = *shape else {
        return Err(format!("Unexpected ONNX output shape: {shape:?}"));
    };
    if rows <= 0 || cols <= 0 || (rows as usize).checked_mul(cols as usize) != Some(data.len()) {
        return Err(format!("Invalid ONNX output size: {shape:?}"));
    }
    let mut boxes = Vec::new();
    let mut add = |class, classes, confidence: f32, xyxy: [f32; 4]| {
        let Some(kind) = DetectionKind::from_class_id(class, classes) else {
            return;
        };
        if !(threshold..=1.0).contains(&confidence) || !xyxy.iter().all(|v| v.is_finite()) {
            return;
        }
        let x = |v: f32| ((v - pad_x) / scale).clamp(0., width as f32);
        let y = |v: f32| ((v - pad_y) / scale).clamp(0., height as f32);
        let [l, t, r, b] = xyxy;
        let pw = (x(r) - x(l)).round() as i32;
        let ph = (y(b) - y(t)).round() as i32;
        if pw > 2 && ph > 2 {
            boxes.push(Detection {
                kind,
                confidence,
                x: x(l).round() as i32,
                y: y(t).round() as i32,
                width: pw,
                height: ph,
            });
        }
    };
    if cols == 6 {
        for row in data.chunks_exact(6) {
            if row[4] >= threshold && matches!(row[5], 0.0 | 1.0 | 2.0) {
                add(row[5] as usize, 3, row[4], [row[0], row[1], row[2], row[3]]);
            }
        }
    } else if matches!(rows, 5 | 6 | 7 | 9) {
        let classes = rows as usize - 4;
        let anchors = cols as usize;
        for i in 0..anchors {
            let at = |c: usize| data[c * anchors + i];
            let mut class = 0;
            for c in 1..classes {
                if at(4 + c) > at(4 + class) {
                    class = c;
                }
            }
            if at(4 + class) < threshold {
                continue;
            }
            let (cx, cy, dx, dy) = (at(0), at(1), at(2) * 0.5, at(3) * 0.5);
            add(
                class,
                classes,
                at(4 + class),
                [cx - dx, cy - dy, cx + dx, cy + dy],
            );
        }
    } else {
        return Err(format!("Unsupported ONNX output shape: {shape:?}"));
    }
    Ok(nms(boxes, 0.45))
}

fn letterbox_bgra_to_nchw(
    bgra: &[u8],
    src_w: u32,
    src_h: u32,
    model_size: usize,
) -> (Vec<f32>, f32, f32, f32) {
    let sw = src_w as f32;
    let sh = src_h as f32;
    let target = model_size as f32;
    let scale = (target / sw).min(target / sh);
    let new_w = (sw * scale).round() as usize;
    let new_h = (sh * scale).round() as usize;
    let pad_x = ((model_size - new_w) / 2) as f32;
    let pad_y = ((model_size - new_h) / 2) as f32;
    let px_off = pad_x as usize;
    let py_off = pad_y as usize;

    let plane = model_size * model_size;
    let mut out = vec![114.0 / 255.0; 3 * plane];

    for dy in 0..new_h {
        let sy = ((dy as f32 / scale) as u32).min(src_h - 1);
        let oy = dy + py_off;
        for dx in 0..new_w {
            let sx = ((dx as f32 / scale) as u32).min(src_w - 1);
            let ox = dx + px_off;
            let si = ((sy * src_w + sx) as usize) * 4;
            let oi = oy * model_size + ox;
            out[oi] = bgra[si + 2] as f32 / 255.0;
            out[plane + oi] = bgra[si + 1] as f32 / 255.0;
            out[2 * plane + oi] = bgra[si] as f32 / 255.0;
        }
    }

    (out, scale, pad_x, pad_y)
}

fn iou(a: &Detection, b: &Detection) -> f32 {
    let ax2 = a.x + a.width;
    let ay2 = a.y + a.height;
    let bx2 = b.x + b.width;
    let by2 = b.y + b.height;

    let ix1 = a.x.max(b.x);
    let iy1 = a.y.max(b.y);
    let ix2 = ax2.min(bx2);
    let iy2 = ay2.min(by2);

    let iw = (ix2 - ix1).max(0) as f32;
    let ih = (iy2 - iy1).max(0) as f32;
    let inter = iw * ih;
    let union = (a.width * a.height + b.width * b.height) as f32 - inter;
    if union <= 0.0 {
        0.0
    } else {
        inter / union
    }
}

fn nms(mut dets: Vec<Detection>, iou_thresh: f32) -> Vec<Detection> {
    dets.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut keep = Vec::new();
    for d in dets {
        if keep
            .iter()
            .all(|k: &Detection| k.kind != d.kind || iou(k, &d) < iou_thresh)
        {
            keep.push(d);
        }
    }
    keep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_three_class_rows_at_all_client_sizes_and_retains_aerial_layout() {
        for (w, h) in [(1920, 1080), (1920, 1009), (1366, 768)] {
            let scale = 640.0 / w as f32;
            let pad = ((640 - (h as f32 * scale).round() as u32) / 2) as f32;
            let rows = [
                20.,
                pad,
                70.,
                pad + 50.,
                0.98,
                0.,
                20.,
                pad,
                70.,
                pad + 50.,
                0.90,
                1.,
                20.,
                pad,
                70.,
                pad + 50.,
                0.80,
                2.,
                20.,
                pad,
                70.,
                pad + 50.,
                0.70,
                2.,
                250.,
                pad,
                300.,
                pad + 50.,
                0.20,
                2.,
                300.,
                pad,
                330.,
                pad + 50.,
                0.99,
                3.,
            ];
            let result = decode_predictions(&[1, 6, 6], &rows, w, h, scale, 0., pad, 0.35).unwrap();
            assert_eq!(
                result.iter().map(|d| d.kind).collect::<Vec<_>>(),
                [
                    DetectionKind::Cogmower,
                    DetectionKind::Smiley,
                    DetectionKind::Mechsquito
                ]
            );
            assert_eq!(
                (result[2].x, result[2].y, result[2].width),
                (
                    (20.0 / scale).round() as i32,
                    0,
                    (50.0 / scale).round() as i32
                )
            );
        }
        let air = decode_predictions(
            &[1, 5, 1],
            &[50., 50., 20., 30., 0.9],
            640,
            640,
            1.,
            0.,
            0.,
            0.4,
        )
        .unwrap();
        assert_eq!(
            (air[0].kind, air[0].x, air[0].y),
            (DetectionKind::Cogmower, 40, 35)
        );
    }

    #[test]
    fn maps_five_class_and_legacy_two_class_ids() {
        assert_eq!(
            DetectionKind::from_class_id(0, 5),
            Some(DetectionKind::Cogmower)
        );
        assert_eq!(
            DetectionKind::from_class_id(1, 5),
            Some(DetectionKind::Smiley)
        );
        assert_eq!(
            DetectionKind::from_class_id(2, 5),
            Some(DetectionKind::Sprinkler)
        );
        assert_eq!(
            DetectionKind::from_class_id(3, 5),
            Some(DetectionKind::TargetNeon)
        );
        assert_eq!(
            DetectionKind::from_class_id(4, 5),
            Some(DetectionKind::TargetOrange)
        );
        assert_eq!(DetectionKind::from_class_id(5, 5), None);

        assert_eq!(
            DetectionKind::from_class_id(0, 2),
            Some(DetectionKind::Cogmower)
        );
        assert_eq!(
            DetectionKind::from_class_id(1, 2),
            Some(DetectionKind::Sprinkler)
        );
    }

    #[test]
    fn colorref_matches_bgr_order() {
        assert_eq!(DetectionKind::Cogmower.colorref(), 0x003C3CFF);
        assert_eq!(DetectionKind::Sprinkler.colorref(), 0x00FFFF00);
        assert_eq!(DetectionKind::Smiley.colorref(), 0x0000E6FF);
        assert_eq!(DetectionKind::TargetNeon.colorref(), 0x0050FF50);
        assert_eq!(DetectionKind::TargetOrange.colorref(), 0x00008CFF);
    }

    #[test]
    fn rejects_invalid_and_incompatible_detectors() {
        assert!(YoloDetector::load_from_bytes(b"invalid").is_err());
        assert!(!compatible_output(&[1, 5, 800], false));
        assert!(!compatible_output(&[1, 1000, 6], true));
        assert!(!compatible_output(&[1, 0, 6], false));
        assert!(compatible_output(&[1, 1000, 6], false));
        assert!(compatible_output(&[1, 5, 800], true));
    }

    #[test]
    #[ignore = "requires local compatible ground and aerial models"]
    fn loads_both_best_and_aerial_models_in_same_process() {
        let mut main = YoloDetector::load_default().expect("best.onnx should load");
        let aerial = YoloDetector::load_aerial().expect("aerial.onnx should load");
        assert_eq!(main.input_size(), 640);
        assert!(main
            .detect(&vec![0; 640 * 640 * 4], 640, 640, 0.35)
            .unwrap()
            .is_empty());
        assert_eq!(
            &main.session.outputs()[0].dtype().tensor_shape().unwrap()[..],
            &[1, 1000, 6]
        );
        assert_eq!(aerial.input_size(), 1376);
    }
}
