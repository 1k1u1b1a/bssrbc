use serde::{Deserialize, Serialize};

use crate::paths::FieldId;

pub const PLANTER_SLOTS: usize = 3;
pub const EMPTY_TIME: i64 = 2_147_483_647;
pub const HOUR_SECS: i64 = 3_600;
pub const NECTAR_HOURS: f64 = 24.0;
pub const NECTAR_CAP: f64 = 100.0;
pub const SECONDS_PER_PERCENT: f64 = (HOUR_SECS as f64) * NECTAR_HOURS / NECTAR_CAP;
pub const AUTO_HOURS: [f64; 5] = [6.0, 4.0, 3.0, 2.0, 1.5];
pub const COVERAGE_SECONDS: i64 = 5_400;
pub const DAY_SECONDS: i64 = 86_400;
pub const PLACEMENT_ATTEMPTS: usize = 10;
pub const HARVEST_ATTEMPTS: usize = 5;
pub const INVENTORY_SCROLL: usize = 4;
pub const INVENTORY_MAX_SCROLLS: usize = 100;
pub const SYNC_WINDOW_AUTO: i64 = 600;
pub const POLL_MS: u64 = 100;
pub const FRAME_MS: u64 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Nectar {
    Comforting,
    Refreshing,
    Satisfying,
    Motivating,
    Invigorating,
}

impl Nectar {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Comforting => "Comforting",
            Self::Refreshing => "Refreshing",
            Self::Satisfying => "Satisfying",
            Self::Motivating => "Motivating",
            Self::Invigorating => "Invigorating",
        }
    }

    pub fn bar_rgb(self) -> (u8, u8, u8) {
        match self {
            Self::Comforting => (0x7E, 0x9E, 0xB3),
            Self::Motivating => (0x93, 0x7D, 0xB3),
            Self::Satisfying => (0xB3, 0x98, 0xA7),
            Self::Refreshing => (0x78, 0xB3, 0x75),
            Self::Invigorating => (0xB3, 0x59, 0x51),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlanterKind {
    Plastic,
    Candy,
    BlueClay,
    RedClay,
    Tacky,
    Pesticide,
    HeatTreated,
    Hydroponic,
    Petal,
    PlanterOfPlenty,
}

impl PlanterKind {
    pub const ALL: [PlanterKind; 10] = [
        Self::Plastic,
        Self::Candy,
        Self::BlueClay,
        Self::RedClay,
        Self::Tacky,
        Self::Pesticide,
        Self::HeatTreated,
        Self::Hydroponic,
        Self::Petal,
        Self::PlanterOfPlenty,
    ];

    pub fn bit(self) -> u32 {
        match self {
            Self::Plastic => 1 << 0,
            Self::Candy => 1 << 1,
            Self::BlueClay => 1 << 2,
            Self::RedClay => 1 << 3,
            Self::Tacky => 1 << 4,
            Self::Pesticide => 1 << 5,
            Self::HeatTreated => 1 << 6,
            Self::Hydroponic => 1 << 7,
            Self::Petal => 1 << 8,
            Self::PlanterOfPlenty => 1 << 9,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Plastic => "Plastic Planter",
            Self::Candy => "Candy Planter",
            Self::BlueClay => "Blue Clay Planter",
            Self::RedClay => "Red Clay Planter",
            Self::Tacky => "Tacky Planter",
            Self::Pesticide => "Pesticide Planter",
            Self::HeatTreated => "Heat-Treated Planter",
            Self::Hydroponic => "Hydroponic Planter",
            Self::Petal => "Petal Planter",
            Self::PlanterOfPlenty => "Planter of Plenty",
        }
    }

    pub fn ocr_queries(self) -> &'static [&'static str] {
        match self {
            Self::Plastic => &["Plastic", "P|astic"],
            Self::Candy => &["Candy", "Cand y"],
            Self::RedClay => &["Red Clay", "Red C|ay"],
            Self::BlueClay => &["Blue Clay", "B|ue Clay"],
            Self::Tacky => &["Tacky", "Tack y"],
            Self::Pesticide => &["Pesticide", "Pest1cide"],
            Self::HeatTreated => &[
                "Heat",
                "Treated",
                "Heat-Treated",
                "He@t",
                "Tre@ted",
                "He@t-Tre@ted",
            ],
            Self::Hydroponic => &["Hydroponic", "Hydr0ponic"],
            Self::Petal => &["Petal", "Peta|"],
            Self::PlanterOfPlenty => &[
                "The Planter Of Plenty",
                "The P|anter Of Plenty",
                "The Planter 0f Plenty",
                "The Planter Of P|enty",
                "Planter Of Plenty",
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlanterField {
    Dandelion,
    Bamboo,
    PineTree,
    Coconut,
    Strawberry,
    BlueFlower,
    Pineapple,
    Sunflower,
    Pumpkin,
    Stump,
    Spider,
    Mushroom,
    Rose,
    Pepper,
    MountainTop,
    Clover,
    Cactus,
}

impl PlanterField {
    pub const ALL: [PlanterField; 17] = [
        Self::Dandelion,
        Self::Bamboo,
        Self::PineTree,
        Self::Coconut,
        Self::Strawberry,
        Self::BlueFlower,
        Self::Pineapple,
        Self::Sunflower,
        Self::Pumpkin,
        Self::Stump,
        Self::Spider,
        Self::Mushroom,
        Self::Rose,
        Self::Pepper,
        Self::MountainTop,
        Self::Clover,
        Self::Cactus,
    ];

    pub fn from_field_id(field: FieldId) -> Self {
        match field {
            FieldId::Bamboo => Self::Bamboo,
            FieldId::BlueFlower => Self::BlueFlower,
            FieldId::Cactus => Self::Cactus,
            FieldId::Clover => Self::Clover,
            FieldId::Dandelion => Self::Dandelion,
            FieldId::MountainTop => Self::MountainTop,
            FieldId::Mushroom => Self::Mushroom,
            FieldId::Pineapple => Self::Pineapple,
            FieldId::PineTree => Self::PineTree,
            FieldId::Pumpkin => Self::Pumpkin,
            FieldId::Rose => Self::Rose,
            FieldId::Spider => Self::Spider,
            FieldId::Strawberry => Self::Strawberry,
            FieldId::Sunflower => Self::Sunflower,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Dandelion => "Dandelion",
            Self::Bamboo => "Bamboo",
            Self::PineTree => "Pine Tree",
            Self::Coconut => "Coconut",
            Self::Strawberry => "Strawberry",
            Self::BlueFlower => "Blue Flower",
            Self::Pineapple => "Pineapple",
            Self::Sunflower => "Sunflower",
            Self::Pumpkin => "Pumpkin",
            Self::Stump => "Stump",
            Self::Spider => "Spider",
            Self::Mushroom => "Mushroom",
            Self::Rose => "Rose",
            Self::Pepper => "Pepper",
            Self::MountainTop => "Mountain Top",
            Self::Clover => "Clover",
            Self::Cactus => "Cactus",
        }
    }

    pub fn nectar(self) -> Nectar {
        match self {
            Self::Dandelion | Self::Bamboo | Self::PineTree => Nectar::Comforting,
            Self::Coconut | Self::Strawberry | Self::BlueFlower => Nectar::Refreshing,
            Self::Pineapple | Self::Sunflower | Self::Pumpkin => Nectar::Satisfying,
            Self::Stump | Self::Spider | Self::Mushroom | Self::Rose => Nectar::Motivating,
            Self::Pepper | Self::MountainTop | Self::Clover | Self::Cactus => Nectar::Invigorating,
        }
    }

    pub fn needs_convert_sidestep(self) -> bool {
        matches!(self, Self::Cactus | Self::Sunflower)
    }

    pub fn entries(self) -> &'static [PlanterEntry] {
        use PlanterKind::*;
        match self {
            Self::Dandelion => &[
                PlanterEntry {
                    planter: Petal,
                    rate: 2.13525,
                    grow_time: 35424,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.875,
                    grow_time: 19188,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.4679,
                    grow_time: 41220,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.2291,
                    grow_time: 21096,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.028,
                    grow_time: 42048,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.014,
                    grow_time: 21312,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.0,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.0,
                    grow_time: 36000,
                },
            ],
            Self::Bamboo => &[
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.925,
                    grow_time: 31428,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.6875,
                    grow_time: 44820,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.6,
                    grow_time: 22500,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.425,
                    grow_time: 18216,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.25,
                    grow_time: 28800,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.0,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.0,
                    grow_time: 21600,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.0,
                    grow_time: 43200,
                },
            ],
            Self::PineTree => &[
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.988,
                    grow_time: 30456,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.62,
                    grow_time: 46692,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.452,
                    grow_time: 17856,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.25,
                    grow_time: 28800,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.0,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.0,
                    grow_time: 21600,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.0,
                    grow_time: 36000,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.0,
                    grow_time: 43200,
                },
            ],
            Self::Coconut => &[
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 2.25,
                    grow_time: 38412,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.5,
                    grow_time: 9612,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.447,
                    grow_time: 34848,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.4322,
                    grow_time: 42264,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.2138,
                    grow_time: 21384,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.03,
                    grow_time: 41976,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.015,
                    grow_time: 21312,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.0,
                    grow_time: 28800,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.0,
                    grow_time: 36000,
                },
            ],
            Self::Strawberry => &[
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.6,
                    grow_time: 22500,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.5,
                    grow_time: 9612,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.4,
                    grow_time: 43200,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.345,
                    grow_time: 32148,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.2,
                    grow_time: 21600,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.1725,
                    grow_time: 18432,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.155,
                    grow_time: 43668,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.0,
                    grow_time: 28800,
                },
            ],
            Self::BlueFlower => &[
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.883,
                    grow_time: 32148,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.5,
                    grow_time: 19224,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.407,
                    grow_time: 18432,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.155,
                    grow_time: 43668,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.0,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.0,
                    grow_time: 21600,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.0,
                    grow_time: 36000,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.0,
                    grow_time: 43200,
                },
            ],
            Self::Pineapple => &[
                PlanterEntry {
                    planter: Petal,
                    rate: 2.1675,
                    grow_time: 34884,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.5,
                    grow_time: 9612,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.3,
                    grow_time: 36000,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.25,
                    grow_time: 28800,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.218,
                    grow_time: 21312,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.03,
                    grow_time: 41976,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.025,
                    grow_time: 42156,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.0125,
                    grow_time: 21348,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
            ],
            Self::Sunflower => &[
                PlanterEntry {
                    planter: Petal,
                    rate: 2.01225,
                    grow_time: 37584,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.875,
                    grow_time: 19224,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.3,
                    grow_time: 36000,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.2501,
                    grow_time: 20736,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.0835,
                    grow_time: 39888,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.075,
                    grow_time: 40212,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.0375,
                    grow_time: 20844,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.0,
                    grow_time: 14400,
                },
            ],
            Self::Pumpkin => &[
                PlanterEntry {
                    planter: Petal,
                    rate: 1.9275,
                    grow_time: 39240,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.3,
                    grow_time: 36000,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.266,
                    grow_time: 20484,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.25,
                    grow_time: 28800,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.11,
                    grow_time: 38952,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.105,
                    grow_time: 39096,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.0525,
                    grow_time: 20556,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.0,
                    grow_time: 14400,
                },
            ],
            Self::Stump => &[
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 2.25,
                    grow_time: 38412,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.442,
                    grow_time: 41940,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.375,
                    grow_time: 31428,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.3,
                    grow_time: 36000,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.2,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.1875,
                    grow_time: 18216,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.095,
                    grow_time: 46044,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.015,
                    grow_time: 21312,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.0,
                    grow_time: 28800,
                },
            ],
            Self::Spider => &[
                PlanterEntry {
                    planter: Pesticide,
                    rate: 2.08,
                    grow_time: 22500,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.5,
                    grow_time: 33588,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.4,
                    grow_time: 43200,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.2,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.0,
                    grow_time: 21600,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.0,
                    grow_time: 21600,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.0,
                    grow_time: 28800,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.0,
                    grow_time: 43200,
                },
            ],
            Self::Mushroom => &[
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.8795,
                    grow_time: 32184,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.5,
                    grow_time: 19224,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.3,
                    grow_time: 36000,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.2,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.17125,
                    grow_time: 18432,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.1575,
                    grow_time: 43560,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.0,
                    grow_time: 21600,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.0,
                    grow_time: 43200,
                },
            ],
            Self::Rose => &[
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.974,
                    grow_time: 30672,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.3,
                    grow_time: 36000,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.205,
                    grow_time: 17928,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.2,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.09,
                    grow_time: 46260,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.0,
                    grow_time: 21600,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.0,
                    grow_time: 28800,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.0,
                    grow_time: 43200,
                },
            ],
            Self::Pepper => &[
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 2.25,
                    grow_time: 38412,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 2.044,
                    grow_time: 29592,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.476,
                    grow_time: 17568,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.04,
                    grow_time: 48492,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.0,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.0,
                    grow_time: 21600,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.0,
                    grow_time: 28800,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.0,
                    grow_time: 36000,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.0,
                    grow_time: 43200,
                },
            ],
            Self::MountainTop => &[
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 2.25,
                    grow_time: 38412,
                },
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.75,
                    grow_time: 34560,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.35,
                    grow_time: 19224,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.25,
                    grow_time: 34560,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.125,
                    grow_time: 19224,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.0,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.0,
                    grow_time: 28800,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.0,
                    grow_time: 36000,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.0,
                    grow_time: 50400,
                },
            ],
            Self::Clover => &[
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.638,
                    grow_time: 36936,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.5,
                    grow_time: 19224,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.302,
                    grow_time: 19908,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.17,
                    grow_time: 38052,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.16,
                    grow_time: 43452,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.085,
                    grow_time: 19908,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.0,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.0,
                    grow_time: 36000,
                },
            ],
            Self::Cactus => &[
                PlanterEntry {
                    planter: HeatTreated,
                    rate: 1.701,
                    grow_time: 35568,
                },
                PlanterEntry {
                    planter: PlanterOfPlenty,
                    rate: 1.5,
                    grow_time: 57600,
                },
                PlanterEntry {
                    planter: RedClay,
                    rate: 1.329,
                    grow_time: 19512,
                },
                PlanterEntry {
                    planter: Hydroponic,
                    rate: 1.25,
                    grow_time: 34560,
                },
                PlanterEntry {
                    planter: BlueClay,
                    rate: 1.125,
                    grow_time: 19224,
                },
                PlanterEntry {
                    planter: Petal,
                    rate: 1.035,
                    grow_time: 48708,
                },
                PlanterEntry {
                    planter: Plastic,
                    rate: 1.0,
                    grow_time: 7200,
                },
                PlanterEntry {
                    planter: Candy,
                    rate: 1.0,
                    grow_time: 14400,
                },
                PlanterEntry {
                    planter: Tacky,
                    rate: 1.0,
                    grow_time: 28800,
                },
                PlanterEntry {
                    planter: Pesticide,
                    rate: 1.0,
                    grow_time: 36000,
                },
            ],
        }
    }

    pub fn planter_entry(self, planter: PlanterKind) -> Option<PlanterEntry> {
        self.entries()
            .iter()
            .copied()
            .find(|e| e.planter == planter)
    }

    pub fn grow_time(self, planter: PlanterKind) -> i64 {
        self.planter_entry(planter)
            .map(|e| e.grow_time)
            .unwrap_or(EMPTY_TIME)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanterEntry {
    pub planter: PlanterKind,
    pub rate: f64,
    pub grow_time: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_fields_cover_all_ten_reusable_planters_uniquely() {
        assert!((SECONDS_PER_PERCENT - 864.0).abs() < 1e-9);
        assert_eq!(PlanterField::ALL.len(), 17);
        assert_eq!(PlanterKind::ALL.len(), 10);
        let mut bit_union = 0u32;
        for planter in PlanterKind::ALL {
            assert_eq!(bit_union & planter.bit(), 0);
            bit_union |= planter.bit();
        }
        assert_eq!(bit_union, (1 << 10) - 1);

        for field in PlanterField::ALL {
            let entries = field.entries();
            assert_eq!(entries.len(), 10, "{field:?} should have 10 entries");
            let mut seen = 0u32;
            for entry in entries {
                assert_eq!(
                    seen & entry.planter.bit(),
                    0,
                    "dup {:?} in {:?}",
                    entry.planter,
                    field
                );
                seen |= entry.planter.bit();
                assert!(entry.rate > 0.0);
                assert!(entry.grow_time >= 7200);
            }
        }
        assert_eq!(
            PlanterField::from_field_id(FieldId::PineTree),
            PlanterField::PineTree
        );
        assert_eq!(
            PlanterField::Pepper.grow_time(PlanterKind::PlanterOfPlenty),
            38412
        );
    }
}
