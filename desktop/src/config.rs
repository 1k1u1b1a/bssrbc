use std::{collections::HashMap, env, fs, path::PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpgradeRuleConfig {
    pub enabled: bool,
    pub lock_next_round: bool,
    pub priority: i32,
}

impl Default for UpgradeRuleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            lock_next_round: false,
            priority: 50,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MacroConfig {
    pub preset: String,
    #[serde(default)]
    pub round_aim: String,
    pub hive_slot: String,
    pub private_server: String,
    pub launch_mode: String,
    pub move_speed: String,
    pub hasty_bee_included: bool,
    pub kill_golden_cogmower: bool,
    pub kill_mobs_before_run: bool,
    pub reroll_r10_red: bool,
    pub use_r10_stingers: bool,
    pub save_roof_screenshots: bool,
    pub save_log: bool,
    pub stingers_slot: u8,
    pub r10_combat_overlay: bool,
    pub resume_round: u32,
    pub wait_between_rounds: u32,
    pub gumdrops_slot: u8,
    pub sync_alt_gumdrops: bool,
    pub alt_name: String,
    pub drive_to_buy: String,
    pub fav_field_red: String,
    pub fav_field_blue: String,
    pub fav_field_white: String,
    pub collect_robo_pass: bool,
    pub buy_robo_passes: bool,
    pub quest_priorities: HashMap<String, HashMap<String, i32>>,
    pub bee_priorities: HashMap<String, i32>,
    pub upgrade_rules: HashMap<String, UpgradeRuleConfig>,
    pub hotkey_start: String,
    pub hotkey_pause: String,
    pub hotkey_stop: String,
}

impl Default for MacroConfig {
    fn default() -> Self {
        Self {
            preset: "blue".to_string(),
            round_aim: "9".to_string(),
            hive_slot: "1".to_string(),
            private_server: String::new(),
            launch_mode: "deeplink".to_string(),
            move_speed: "29".to_string(),
            hasty_bee_included: false,
            kill_golden_cogmower: false,
            kill_mobs_before_run: true,
            reroll_r10_red: false,
            use_r10_stingers: false,
            save_roof_screenshots: false,
            save_log: true,
            stingers_slot: 3,
            r10_combat_overlay: false,
            resume_round: 0,
            wait_between_rounds: 10,
            gumdrops_slot: 2,
            sync_alt_gumdrops: false,
            alt_name: String::new(),
            drive_to_buy: "red".to_string(),
            fav_field_red: "rose".to_string(),
            fav_field_blue: "pine-tree".to_string(),
            fav_field_white: "spider".to_string(),
            collect_robo_pass: false,
            buy_robo_passes: false,
            quest_priorities: HashMap::new(),
            bee_priorities: HashMap::new(),
            upgrade_rules: HashMap::new(),
            hotkey_start: "F1".to_string(),
            hotkey_pause: "F2".to_string(),
            hotkey_stop: "F3".to_string(),
        }
    }
}

impl MacroConfig {
    pub fn aim_round(&self) -> u32 {
        let cap = match self.preset.to_ascii_lowercase().as_str() {
            "red" => 14,
            _ => 9,
        };
        self.round_aim
            .trim()
            .parse::<u32>()
            .unwrap_or(cap)
            .clamp(1, cap)
    }

    pub fn apply_capabilities(&mut self, ground: bool) {
        self.normalize();
        if !ground {
            self.round_aim = self.aim_round().min(9).to_string();
            if self.resume_round >= 10 {
                self.resume_round = 0;
            }
            self.reroll_r10_red = false;
            self.use_r10_stingers = false;
            self.r10_combat_overlay = false;
            self.save_roof_screenshots = false;
        }
    }

    pub fn normalize(&mut self) {
        self.round_aim = self.aim_round().to_string();
        self.alt_name = self.alt_name.trim().chars().take(32).collect();
        self.gumdrops_slot = self.gumdrops_slot.clamp(1, 7);
        self.stingers_slot = self.stingers_slot.clamp(1, 7);
        self.resume_round = self.resume_round.min(25);
        self.wait_between_rounds = self.wait_between_rounds.min(60);
        self.kill_golden_cogmower = false;
        let sanitize_field = |raw: &str, fallback: &str| {
            let slug = raw.trim().to_ascii_lowercase();
            if matches!(
                slug.as_str(),
                "bamboo"
                    | "blue-flower"
                    | "cactus"
                    | "clover"
                    | "dandelion"
                    | "mountain-top"
                    | "mushroom"
                    | "pineapple"
                    | "pine-tree"
                    | "pumpkin"
                    | "rose"
                    | "spider"
                    | "strawberry"
                    | "sunflower"
            ) {
                slug
            } else {
                fallback.to_string()
            }
        };
        self.fav_field_red = sanitize_field(&self.fav_field_red, "rose");
        self.fav_field_blue = sanitize_field(&self.fav_field_blue, "pine-tree");
        self.fav_field_white = sanitize_field(&self.fav_field_white, "spider");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_caps_apply_to_missing_and_saved_rounds() {
        for (preset, cap) in [("red", 14), ("blue", 9), ("white", 9)] {
            let mut cfg: MacroConfig =
                serde_json::from_value(serde_json::json!({"preset":preset})).unwrap();
            cfg.normalize();
            assert_eq!(cfg.round_aim, cap.to_string());
            cfg.round_aim = "99".into();
            assert_eq!(cfg.aim_round(), cap);
            cfg.round_aim = "6".into();
            assert_eq!(cfg.aim_round(), 6);
            cfg.round_aim = "0".into();
            assert_eq!(cfg.aim_round(), 1);
        }
    }

    #[test]
    fn alt_preferences_round_trip_without_changing_fresh_defaults() {
        let mut cfg = MacroConfig::default();
        assert_eq!(cfg.launch_mode, "deeplink");
        assert_eq!(cfg.move_speed, "29");
        assert_eq!(cfg.hive_slot, "1");
        assert!(!cfg.sync_alt_gumdrops);
        assert!(cfg.kill_mobs_before_run);
        assert!(
            serde_json::from_str::<MacroConfig>("{}")
                .unwrap()
                .kill_mobs_before_run
        );
        assert!(!cfg.reroll_r10_red);
        assert!(!cfg.use_r10_stingers);
        assert!(!cfg.r10_combat_overlay);
        assert!(!cfg.save_roof_screenshots);
        assert_eq!(cfg.stingers_slot, 3);
        assert_eq!(cfg.gumdrops_slot, 2);
        assert_eq!(cfg.wait_between_rounds, 10);
        assert_eq!(
            serde_json::from_str::<MacroConfig>("{}")
                .unwrap()
                .wait_between_rounds,
            10
        );
        assert_eq!(
            serde_json::from_str::<MacroConfig>("{}")
                .unwrap()
                .gumdrops_slot,
            2
        );
        assert!(!cfg.hasty_bee_included);
        assert!(cfg.save_log);
        cfg.save_log = false;
        cfg.alt_name = "  Collector  ".into();
        cfg.sync_alt_gumdrops = true;
        cfg.gumdrops_slot = 8;
        cfg.wait_between_rounds = 99;
        cfg.kill_mobs_before_run = false;
        cfg.reroll_r10_red = true;
        cfg.use_r10_stingers = true;
        cfg.r10_combat_overlay = true;
        cfg.resume_round = 10;
        cfg.save_roof_screenshots = true;
        cfg.stingers_slot = 0;
        cfg.hasty_bee_included = true;
        cfg.kill_golden_cogmower = true;
        cfg.normalize();
        let restored: MacroConfig =
            serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(restored.alt_name, "Collector");
        assert!(restored.sync_alt_gumdrops);
        assert_eq!(restored.gumdrops_slot, 7);
        assert_eq!(restored.wait_between_rounds, 60);
        assert!(!restored.kill_mobs_before_run);
        assert!(restored.reroll_r10_red);
        assert!(restored.use_r10_stingers);
        assert!(restored.r10_combat_overlay);
        assert_eq!(restored.resume_round, 10);
        assert!(restored.save_roof_screenshots);
        assert!(!restored.save_log);
        assert_eq!(restored.stingers_slot, 1);
        assert!(restored.hasty_bee_included);
        assert!(!restored.kill_golden_cogmower);
    }

    #[test]
    fn favorite_fields_reject_removed_fields_and_round_trip() {
        let mut cfg = MacroConfig::default();
        cfg.fav_field_red = "pepper".into();
        cfg.fav_field_blue = "coconut".into();
        cfg.fav_field_white = "stump".into();
        cfg.normalize();
        assert_eq!(cfg.fav_field_red, "rose");
        assert_eq!(cfg.fav_field_blue, "pine-tree");
        assert_eq!(cfg.fav_field_white, "spider");

        cfg.fav_field_red = "strawberry".into();
        cfg.fav_field_blue = "bamboo".into();
        cfg.fav_field_white = "dandelion".into();
        cfg.normalize();
        assert_eq!(cfg.fav_field_red, "strawberry");
        assert_eq!(cfg.fav_field_blue, "bamboo");
        assert_eq!(cfg.fav_field_white, "dandelion");
    }
}

pub fn config_path() -> PathBuf {
    if let Ok(appdata) = env::var("APPDATA") {
        let dir = PathBuf::from(appdata).join("RBC-Macro-Source");
        let _ = fs::create_dir_all(&dir);
        return dir.join("config.json");
    }
    PathBuf::from("rbc-macro-config.json")
}

pub fn load_config() -> MacroConfig {
    let path = config_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut cfg) = serde_json::from_str::<MacroConfig>(&raw) {
            cfg.normalize();
            return cfg;
        }
    }
    let default_cfg = MacroConfig::default();
    let _ = save_config(&default_cfg);
    default_cfg
}

pub fn save_config(cfg: &MacroConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Failed to serialize config: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write config: {e}"))?;
    Ok(())
}

#[test]
fn saved_settings_cannot_enable_round_ten_without_ground_detector() {
    let mut cfg: MacroConfig = serde_json::from_str(
        r#"{
        "preset":"red","round_aim":"14","resume_round":10,"use_r10_stingers":true,
        "r10_combat_overlay":true,"save_roof_screenshots":true,"reroll_r10_red":true
    }"#,
    )
    .unwrap();
    cfg.apply_capabilities(true);
    assert_eq!((cfg.aim_round(), cfg.resume_round), (14, 10));
    assert!(cfg.r10_combat_overlay && cfg.use_r10_stingers);
    cfg.apply_capabilities(false);
    assert_eq!((cfg.aim_round(), cfg.resume_round), (9, 0));
    assert!(!cfg.r10_combat_overlay && !cfg.use_r10_stingers);
    assert!(!cfg.save_roof_screenshots && !cfg.reroll_r10_red);
}
