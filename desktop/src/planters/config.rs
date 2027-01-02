use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::PathBuf,
};

use serde::{Deserialize, Serialize};

use super::data::{Nectar, PlanterField, PlanterKind, EMPTY_TIME, PLANTER_SLOTS};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum NectarPreset {
    Custom,
    #[default]
    Blue,
    Red,
    White,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum HarvestMode {
    #[default]
    Timed,
    Auto,
    Full,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NectarPriority {
    pub nectar: Option<Nectar>,
    pub min_percent: u8,
}

impl Default for NectarPriority {
    fn default() -> Self {
        Self {
            nectar: None,
            min_percent: 80,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanterSlotState {
    pub name: Option<PlanterKind>,
    pub field: Option<PlanterField>,
    pub nectar: Option<Nectar>,
    pub harvest_time: i64,
    pub est_percent: f64,
    pub harvest_now: bool,
}

impl Default for PlanterSlotState {
    fn default() -> Self {
        Self {
            name: None,
            field: None,
            nectar: None,
            harvest_time: EMPTY_TIME,
            est_percent: 0.0,
            harvest_now: false,
        }
    }
}

impl PlanterSlotState {
    pub fn is_empty(&self) -> bool {
        self.name.is_none() || self.field.is_none()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PlantersState {
    pub enabled: bool,
    pub nectar_preset: NectarPreset,
    pub nectar_priorities: [NectarPriority; 5],
    pub harvest_mode: HarvestMode,
    pub harvest_interval_hours: f64,
    pub only_gather_in_planter_field: bool,
    pub gather_field_sipping: bool,
    pub allowed_planters: BTreeSet<PlanterKind>,
    pub max_allowed_planters: u8,
    pub allowed_fields: BTreeSet<PlanterField>,
    pub convert_full_bag_harvest: bool,
    pub gather_planter_loot: bool,

    pub slots: [PlanterSlotState; PLANTER_SLOTS],
    pub last_nectar_field: BTreeMap<Nectar, PlanterField>,
    pub total_collected: u64,
    pub session_collected: u64,
    pub nectar_levels: BTreeMap<Nectar, f64>,
    pub skipped_nectars: BTreeMap<Nectar, u32>,

    #[serde(skip)]
    pub live_field: Option<PlanterField>,
}

impl Default for PlantersState {
    fn default() -> Self {
        use PlanterField::*;
        use PlanterKind::*;
        let mut s = Self {
            enabled: false,
            nectar_preset: NectarPreset::Blue,
            nectar_priorities: Default::default(),
            harvest_mode: HarvestMode::Timed,
            harvest_interval_hours: 2.0,
            only_gather_in_planter_field: false,
            gather_field_sipping: false,
            allowed_planters: [Plastic, Candy, BlueClay, RedClay, Tacky]
                .into_iter()
                .collect(),
            max_allowed_planters: 3,
            allowed_fields: [
                Dandelion, Sunflower, BlueFlower, Clover, Spider, Strawberry, Pineapple, Cactus,
                PineTree, Rose, Pepper,
            ]
            .into_iter()
            .collect(),
            convert_full_bag_harvest: false,
            gather_planter_loot: true,
            slots: Default::default(),
            last_nectar_field: BTreeMap::new(),
            total_collected: 0,
            session_collected: 0,
            nectar_levels: BTreeMap::new(),
            skipped_nectars: BTreeMap::new(),
            live_field: None,
        };
        s.apply_nectar_preset(NectarPreset::Blue);
        s
    }
}

impl PlantersState {
    pub fn apply_nectar_preset(&mut self, preset: NectarPreset) {
        use Nectar::*;
        use PlanterField::*;
        self.nectar_preset = preset;
        let (order, fields): ([(Nectar, u8); 5], &[PlanterField]) = match preset {
            NectarPreset::Custom => return,
            NectarPreset::Blue => (
                [
                    (Comforting, 70),
                    (Motivating, 80),
                    (Satisfying, 80),
                    (Refreshing, 80),
                    (Invigorating, 40),
                ],
                &[
                    Dandelion, PineTree, Spider, Rose, Sunflower, Pineapple, BlueFlower,
                    Strawberry, Clover, Cactus, Pepper,
                ],
            ),
            NectarPreset::Red => (
                [
                    (Invigorating, 70),
                    (Refreshing, 80),
                    (Motivating, 80),
                    (Satisfying, 80),
                    (Comforting, 40),
                ],
                &[
                    Cactus, Pepper, BlueFlower, Strawberry, Spider, Rose, Sunflower, Pineapple,
                    Pumpkin, Dandelion, Bamboo, PineTree,
                ],
            ),
            NectarPreset::White => (
                [
                    (Satisfying, 70),
                    (Motivating, 80),
                    (Refreshing, 80),
                    (Comforting, 80),
                    (Invigorating, 40),
                ],
                &[
                    Sunflower, Pineapple, Spider, Rose, BlueFlower, Strawberry, Dandelion, Bamboo,
                    PineTree, Clover, Cactus, Pepper,
                ],
            ),
        };
        for (i, (nectar, min_percent)) in order.into_iter().enumerate() {
            self.nectar_priorities[i] = NectarPriority {
                nectar: Some(nectar),
                min_percent,
            };
        }
        self.allowed_fields = fields.iter().copied().collect();
    }

    pub fn needs_work(&self, now: i64) -> bool {
        if !self.enabled {
            return false;
        }
        let any_due = self
            .slots
            .iter()
            .any(|sl| !sl.is_empty() && (sl.harvest_now || sl.harvest_time <= now));
        if any_due {
            return true;
        }
        let occupied = self.slots.iter().filter(|sl| !sl.is_empty()).count();
        occupied < (self.max_allowed_planters as usize).min(PLANTER_SLOTS)
            && !self.allowed_planters.is_empty()
            && !self.allowed_fields.is_empty()
    }

    pub fn normalize(&mut self) {
        self.max_allowed_planters = self.max_allowed_planters.clamp(1, 3);
        if !self.harvest_interval_hours.is_finite() || self.harvest_interval_hours <= 0.0 {
            self.harvest_interval_hours = 2.0;
        } else {
            self.harvest_interval_hours = self.harvest_interval_hours.clamp(0.5, 99.0);
        }

        let mut seen = BTreeSet::new();
        let mut closed = false;
        for entry in &mut self.nectar_priorities {
            entry.min_percent = ((entry.min_percent.clamp(10, 90) + 5) / 10) * 10;
            if closed {
                entry.nectar = None;
                continue;
            }
            match entry.nectar {
                None => closed = true,
                Some(n) if !seen.insert(n) => {
                    entry.nectar = None;
                    closed = true;
                }
                Some(_) => {}
            }
        }

        for slot in &mut self.slots {
            if let (Some(_), Some(field)) = (slot.name, slot.field) {
                slot.nectar = Some(field.nectar());
                slot.est_percent = slot.est_percent.clamp(0.0, 100.0);
            } else if slot.name.is_none() || slot.field.is_none() {
                slot.clear();
            }
        }
    }

    pub fn apply_settings_from(&mut self, incoming: PlantersState) {
        self.enabled = incoming.enabled;
        self.nectar_preset = incoming.nectar_preset;
        self.nectar_priorities = incoming.nectar_priorities;
        self.harvest_mode = incoming.harvest_mode;
        self.harvest_interval_hours = incoming.harvest_interval_hours;
        self.only_gather_in_planter_field = incoming.only_gather_in_planter_field;
        self.gather_field_sipping = incoming.gather_field_sipping;
        self.allowed_planters = incoming.allowed_planters;
        self.max_allowed_planters = incoming.max_allowed_planters;
        self.allowed_fields = incoming.allowed_fields;
        self.convert_full_bag_harvest = incoming.convert_full_bag_harvest;
        self.gather_planter_loot = incoming.gather_planter_loot;
        self.normalize();
    }
}

pub fn planters_path() -> PathBuf {
    if let Ok(appdata) = env::var("APPDATA") {
        let dir = PathBuf::from(appdata).join("RBC-Macro-Source");
        let _ = fs::create_dir_all(&dir);
        return dir.join("planters.json");
    }
    PathBuf::from("rbc-macro-planters.json")
}

pub fn load_planters() -> PlantersState {
    let path = planters_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut state) = serde_json::from_str::<PlantersState>(&raw) {
            state.normalize();
            return state;
        }
    }
    let state = PlantersState::default();
    let _ = save_planters(&state);
    state
}

pub fn save_planters(state: &PlantersState) -> Result<(), String> {
    let path = planters_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create planters dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("Failed to serialize planters state: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("Failed to write planters state: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("Failed to commit planters state: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_match_natro_defaults() {
        let mut s = PlantersState::default();
        assert!(!s.enabled);
        assert_eq!(s.nectar_preset, NectarPreset::Blue);
        assert_eq!(s.nectar_priorities[0].nectar, Some(Nectar::Comforting));
        assert_eq!(s.nectar_priorities[0].min_percent, 70);
        assert_eq!(s.nectar_priorities[4].nectar, Some(Nectar::Invigorating));
        assert_eq!(s.nectar_priorities[4].min_percent, 40);
        assert!(!s.allowed_fields.contains(&PlanterField::Bamboo));
        assert!(s.allowed_fields.contains(&PlanterField::PineTree));

        s.apply_nectar_preset(NectarPreset::Red);
        assert_eq!(s.nectar_priorities[0].nectar, Some(Nectar::Invigorating));
        assert!(s.allowed_fields.contains(&PlanterField::Pumpkin));
        assert!(!s.allowed_fields.contains(&PlanterField::Clover));

        s.apply_nectar_preset(NectarPreset::White);
        assert_eq!(s.nectar_priorities[0].nectar, Some(Nectar::Satisfying));
        assert!(s.allowed_fields.contains(&PlanterField::Bamboo));
        assert!(!s.allowed_fields.contains(&PlanterField::Pumpkin));
    }

    #[test]
    fn normalize_cascades_none_and_checks_needs_work() {
        let mut s = PlantersState::default();
        s.nectar_priorities[1].nectar = Some(Nectar::Comforting);
        s.nectar_priorities[0].min_percent = 95;
        s.normalize();
        assert_eq!(s.nectar_priorities[0].min_percent, 90);
        assert_eq!(s.nectar_priorities[1].nectar, None);
        assert_eq!(s.nectar_priorities[2].nectar, None);
        assert!(!s.needs_work(1000));
        s.enabled = true;
        assert!(s.needs_work(1000));
    }
}
