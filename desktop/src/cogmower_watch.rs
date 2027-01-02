use crate::{detector::YoloDetector, paths::FieldId};
use std::sync::{Arc, Mutex};

pub type LogFn = Arc<dyn Fn(&str, String) + Send + Sync>;
pub const MOWER_THRESHOLD: f32 = 0.35;

pub struct CogmowerWatch {
    pub cactus_capture: Option<crate::cactus_scan::CactusCapture>,
    pub(crate) detector: Option<Arc<Mutex<YoloDetector>>>,
    log: LogFn,
}

impl CogmowerWatch {
    pub fn new(detector: Option<Arc<Mutex<YoloDetector>>>, log: LogFn) -> Self {
        Self {
            cactus_capture: None,
            detector,
            log,
        }
    }

    pub fn enter_field(&self, field: FieldId) {
        if !crate::input::stop_requested() {
            (self.log)("INFO", format!("Entered {field:?}"));
        }
    }
}
