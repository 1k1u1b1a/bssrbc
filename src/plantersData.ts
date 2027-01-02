import type { DropdownOption } from './data';

const planterImages = import.meta.glob('/assets/planters/*.png', {
  eager: true,
  query: '?url',
  import: 'default',
}) as Record<string, string>;

const nectarImages = import.meta.glob('/assets/nectars/*.png', {
  eager: true,
  query: '?url',
  import: 'default',
}) as Record<string, string>;

const fieldImages = import.meta.glob('/assets/fields/*.png', {
  eager: true,
  query: '?url',
  import: 'default',
}) as Record<string, string>;

export const EMPTY_PLANTER_TIME = 2_147_483_647;

export type NectarPreset = 'custom' | 'blue' | 'red' | 'white';
export type HarvestMode = 'timed' | 'auto' | 'full';

export type NectarKey =
  | 'comforting'
  | 'refreshing'
  | 'satisfying'
  | 'motivating'
  | 'invigorating';

export type PlanterKey =
  | 'plastic'
  | 'candy'
  | 'blue-clay'
  | 'red-clay'
  | 'tacky'
  | 'pesticide'
  | 'heat-treated'
  | 'hydroponic'
  | 'petal'
  | 'planter-of-plenty';

export type PlanterFieldKey =
  | 'dandelion'
  | 'bamboo'
  | 'pine-tree'
  | 'coconut'
  | 'strawberry'
  | 'blue-flower'
  | 'pineapple'
  | 'sunflower'
  | 'pumpkin'
  | 'stump'
  | 'spider'
  | 'mushroom'
  | 'rose'
  | 'pepper'
  | 'mountain-top'
  | 'clover'
  | 'cactus';

export interface NectarDef {
  key: NectarKey;
  label: string;
  color: string;
  image: string;
}

export const NECTARS: NectarDef[] = [
  { key: 'comforting', label: 'Comforting', color: '#7e9eb3', image: nectarImages['/assets/nectars/comforting.png'] },
  { key: 'refreshing', label: 'Refreshing', color: '#78b375', image: nectarImages['/assets/nectars/refreshing.png'] },
  { key: 'satisfying', label: 'Satisfying', color: '#b398a7', image: nectarImages['/assets/nectars/satisfying.png'] },
  { key: 'motivating', label: 'Motivating', color: '#937db3', image: nectarImages['/assets/nectars/motivating.png'] },
  { key: 'invigorating', label: 'Invigorating', color: '#b35951', image: nectarImages['/assets/nectars/invigorating.png'] },
];

export const NECTAR_MAP: Record<NectarKey, NectarDef> = Object.fromEntries(
  NECTARS.map((n) => [n.key, n]),
) as Record<NectarKey, NectarDef>;

export interface PlanterDef {
  key: PlanterKey;
  label: string;
  shortLabel: string;
  image: string;
}

export const PLANTERS: PlanterDef[] = [
  { key: 'plastic', label: 'Plastic Planter', shortLabel: 'Plastic', image: planterImages['/assets/planters/PlasticPlanter.png'] },
  { key: 'candy', label: 'Candy Planter', shortLabel: 'Candy', image: planterImages['/assets/planters/CandyPlanter.png'] },
  { key: 'blue-clay', label: 'Blue Clay Planter', shortLabel: 'Blue Clay', image: planterImages['/assets/planters/BlueClayPlanter.png'] },
  { key: 'red-clay', label: 'Red Clay Planter', shortLabel: 'Red Clay', image: planterImages['/assets/planters/RedClayPlanter.png'] },
  { key: 'tacky', label: 'Tacky Planter', shortLabel: 'Tacky', image: planterImages['/assets/planters/TackyPlanter.png'] },
  { key: 'pesticide', label: 'Pesticide Planter', shortLabel: 'Pesticide', image: planterImages['/assets/planters/PesticidePlanter.png'] },
  { key: 'heat-treated', label: 'Heat-Treated Planter', shortLabel: 'Heat-Treated', image: planterImages['/assets/planters/HeatTreatedPlanter.png'] },
  { key: 'hydroponic', label: 'Hydroponic Planter', shortLabel: 'Hydroponic', image: planterImages['/assets/planters/HydroponicPlanter.png'] },
  { key: 'petal', label: 'Petal Planter', shortLabel: 'Petal', image: planterImages['/assets/planters/PetalPlanter.png'] },
  { key: 'planter-of-plenty', label: 'Planter of Plenty', shortLabel: 'Plenty', image: planterImages['/assets/planters/PlanterOfPlenty.png'] },
];

export const PLANTER_MAP: Record<PlanterKey, PlanterDef> = Object.fromEntries(
  PLANTERS.map((p) => [p.key, p]),
) as Record<PlanterKey, PlanterDef>;

export interface PlanterFieldDef {
  key: PlanterFieldKey;
  label: string;
  zone: string;
  nectar: NectarKey;
  image: string;
}

export const PLANTER_FIELDS: PlanterFieldDef[] = [
  { key: 'dandelion', label: 'Dandelion', zone: 'Starting Zone', nectar: 'comforting', image: fieldImages['/assets/fields/Dandelion.png'] },
  { key: 'sunflower', label: 'Sunflower', zone: 'Starting Zone', nectar: 'satisfying', image: fieldImages['/assets/fields/Sunflower.png'] },
  { key: 'mushroom', label: 'Mushroom', zone: 'Starting Zone', nectar: 'motivating', image: fieldImages['/assets/fields/Mushroom.png'] },
  { key: 'blue-flower', label: 'Blue Flower', zone: 'Starting Zone', nectar: 'refreshing', image: fieldImages['/assets/fields/Blue_Flower.png'] },
  { key: 'clover', label: 'Clover', zone: 'Starting Zone', nectar: 'invigorating', image: fieldImages['/assets/fields/Clover.png'] },

  { key: 'spider', label: 'Spider', zone: '5 Bee Zone', nectar: 'motivating', image: fieldImages['/assets/fields/Spider.png'] },
  { key: 'strawberry', label: 'Strawberry', zone: '5 Bee Zone', nectar: 'refreshing', image: fieldImages['/assets/fields/Strawberry.png'] },
  { key: 'bamboo', label: 'Bamboo', zone: '5 Bee Zone', nectar: 'comforting', image: fieldImages['/assets/fields/Bamboo.png'] },

  { key: 'pineapple', label: 'Pineapple', zone: '10 Bee Zone', nectar: 'satisfying', image: fieldImages['/assets/fields/Pineapple.png'] },
  { key: 'stump', label: 'Stump', zone: '10 Bee Zone', nectar: 'motivating', image: fieldImages['/assets/fields/Stump.png'] },

  { key: 'cactus', label: 'Cactus', zone: '15 Bee Zone', nectar: 'invigorating', image: fieldImages['/assets/fields/Cactus.png'] },
  { key: 'pumpkin', label: 'Pumpkin', zone: '15 Bee Zone', nectar: 'satisfying', image: fieldImages['/assets/fields/Pumpkin.png'] },
  { key: 'pine-tree', label: 'Pine Tree', zone: '15 Bee Zone', nectar: 'comforting', image: fieldImages['/assets/fields/Pine_Tree.png'] },
  { key: 'rose', label: 'Rose', zone: '15 Bee Zone', nectar: 'motivating', image: fieldImages['/assets/fields/Rose.png'] },

  { key: 'mountain-top', label: 'Mountain Top', zone: '25 Bee Zone', nectar: 'invigorating', image: fieldImages['/assets/fields/Mountain_Top.png'] },

  { key: 'coconut', label: 'Coconut', zone: '35 Bee Zone', nectar: 'refreshing', image: fieldImages['/assets/fields/Coconut.png'] },
  { key: 'pepper', label: 'Pepper', zone: '35 Bee Zone', nectar: 'invigorating', image: fieldImages['/assets/fields/Pepper.png'] },
];

export const PLANTER_FIELD_MAP: Record<PlanterFieldKey, PlanterFieldDef> = Object.fromEntries(
  PLANTER_FIELDS.map((f) => [f.key, f]),
) as Record<PlanterFieldKey, PlanterFieldDef>;

export const FIELD_ZONES = [
  'Starting Zone',
  '5 Bee Zone',
  '10 Bee Zone',
  '15 Bee Zone',
  '25 Bee Zone',
  '35 Bee Zone',
] as const;

export const NECTAR_DROPDOWN_OPTIONS: DropdownOption[] = [
  { value: '', label: 'None' },
  ...NECTARS.map((n) => ({ value: n.key, label: n.label, image: n.image })),
];

export const NECTAR_PRESET_OPTIONS: DropdownOption[] = [
  { value: 'blue', label: 'Blue' },
  { value: 'red', label: 'Red' },
  { value: 'white', label: 'White' },
  { value: 'custom', label: 'Custom' },
];

export interface NectarPriorityEntry {
  nectar: NectarKey | null;
  min_percent: number;
}

export interface PlanterSlotState {
  name: PlanterKey | null;
  field: PlanterFieldKey | null;
  nectar: NectarKey | null;
  harvest_time: number;
  est_percent: number;
  harvest_now: boolean;
}

export interface PlantersState {
  enabled: boolean;
  nectar_preset: NectarPreset;
  nectar_priorities: NectarPriorityEntry[];
  harvest_mode: HarvestMode;
  harvest_interval_hours: number;
  only_gather_in_planter_field: boolean;
  gather_field_sipping: boolean;
  allowed_planters: PlanterKey[];
  max_allowed_planters: number;
  allowed_fields: PlanterFieldKey[];
  convert_full_bag_harvest: boolean;
  gather_planter_loot: boolean;

  slots: PlanterSlotState[];
  last_nectar_field: Partial<Record<NectarKey, PlanterFieldKey>>;
  total_collected: number;
  session_collected: number;
  nectar_levels: Partial<Record<NectarKey, number>>;
}

export const NECTAR_PRESETS: Record<Exclude<NectarPreset, 'custom'>, {
  priorities: NectarPriorityEntry[];
  fields: PlanterFieldKey[];
}> = {
  blue: {
    priorities: [
      { nectar: 'comforting', min_percent: 70 },
      { nectar: 'motivating', min_percent: 80 },
      { nectar: 'satisfying', min_percent: 80 },
      { nectar: 'refreshing', min_percent: 80 },
      { nectar: 'invigorating', min_percent: 40 },
    ],
    fields: ['dandelion', 'pine-tree', 'spider', 'rose', 'sunflower', 'pineapple', 'blue-flower', 'strawberry', 'clover', 'cactus', 'pepper'],
  },
  red: {
    priorities: [
      { nectar: 'invigorating', min_percent: 70 },
      { nectar: 'refreshing', min_percent: 80 },
      { nectar: 'motivating', min_percent: 80 },
      { nectar: 'satisfying', min_percent: 80 },
      { nectar: 'comforting', min_percent: 40 },
    ],
    fields: ['cactus', 'pepper', 'blue-flower', 'strawberry', 'spider', 'rose', 'sunflower', 'pineapple', 'pumpkin', 'dandelion', 'bamboo', 'pine-tree'],
  },
  white: {
    priorities: [
      { nectar: 'satisfying', min_percent: 70 },
      { nectar: 'motivating', min_percent: 80 },
      { nectar: 'refreshing', min_percent: 80 },
      { nectar: 'comforting', min_percent: 80 },
      { nectar: 'invigorating', min_percent: 40 },
    ],
    fields: ['sunflower', 'pineapple', 'spider', 'rose', 'blue-flower', 'strawberry', 'dandelion', 'bamboo', 'pine-tree', 'clover', 'cactus', 'pepper'],
  },
};

function emptySlot(): PlanterSlotState {
  return {
    name: null,
    field: null,
    nectar: null,
    harvest_time: EMPTY_PLANTER_TIME,
    est_percent: 0,
    harvest_now: false,
  };
}

export function defaultPlantersState(): PlantersState {
  return {
    enabled: false,
    nectar_preset: 'blue',
    nectar_priorities: NECTAR_PRESETS.blue.priorities.map((p) => ({ ...p })),
    harvest_mode: 'timed',
    harvest_interval_hours: 2,
    only_gather_in_planter_field: false,
    gather_field_sipping: false,
    allowed_planters: ['plastic', 'candy', 'blue-clay', 'red-clay', 'tacky'],
    max_allowed_planters: 3,
    allowed_fields: [...NECTAR_PRESETS.blue.fields],
    convert_full_bag_harvest: false,
    gather_planter_loot: true,
    slots: [emptySlot(), emptySlot(), emptySlot()],
    last_nectar_field: {},
    total_collected: 0,
    session_collected: 0,
    nectar_levels: {},
  };
}

export function formatPlanterTimer(remainingSecs: number): string {
  if (remainingSecs > 360_000) return 'No Planter';
  if (remainingSecs <= 0) return 'Ready';
  const h = Math.floor(remainingSecs / 3600);
  const m = Math.floor((remainingSecs % 3600) / 60);
  const s = remainingSecs % 60;
  if (h > 0) return `${h}h ${m}m ${s}s`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}
