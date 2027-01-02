export const APP_VERSION = 'v0.28.0';

export type TabId =
  | 'main'
  | 'planters'
  | 'alts'
  | 'webhook'
  | 'logs'
  | 'settings'
  | 'rbc';

export type Status = 'idle' | 'generating' | 'done';
export type LogLevel = 'INFO' | 'SUCCESS' | 'WARN' | 'ERROR';
export type Transport = 'ipc';

export interface LogEntry {
  id: number;
  time: string;
  level: LogLevel;
  message: string;
}

export interface StateConfig {
  speed: number;
  intensity: number;
  bloom: number;
  pulse: number;
  smoke: number;
  spots: number;
  spotSize: number;
  colors: string[];
}

export const STATES: Record<Status, StateConfig> = {
  idle: {
    speed: 0.45,
    intensity: 0.12,
    bloom: 0.2,
    pulse: 0.08,
    smoke: 0.18,
    spots: 3,
    spotSize: 0.35,
    colors: ['#2b5cff', '#7a3cff', '#00c2ff'],
  },
  generating: {
    speed: 1.5,
    intensity: 0.42,
    bloom: 0.5,
    pulse: 0.5,
    smoke: 0.55,
    spots: 4,
    spotSize: 0.55,
    colors: ['#0dc1fd', '#d915ef', '#ff3f2ecc', '#ffb800'],
  },
  done: {
    speed: 0.3,
    intensity: 0.1,
    bloom: 0.25,
    pulse: 0,
    smoke: 0.12,
    spots: 2,
    spotSize: 0.5,
    colors: ['#19d38a', '#0dc1fd'],
  },
};


const fieldImages = import.meta.glob('/assets/fields/*.png', {
  eager: true,
  query: '?url',
  import: 'default',
}) as Record<string, string>;

const presetImages = import.meta.glob('/assets/preset/*.webp', {
  eager: true,
  query: '?url',
  import: 'default',
}) as Record<string, string>;

const statImages = import.meta.glob('/assets/stats/*.webp', {
  eager: true,
  query: '?url',
  import: 'default',
}) as Record<string, string>;


export interface DropdownOption {
  value: string;
  label: string;
  description?: string;
  image?: string;
  hint?: string;
}


export type PresetKey = 'red' | 'blue' | 'white';

export const roundLimit = (preset: PresetKey, ground = false) => ground && preset === 'red' ? 14 : 9;

export const GUMDROP_SLOTS: DropdownOption[] = Array.from({ length: 7 }, (_, index) => ({
  value: String(index + 1),
  label: String(index + 1),
}));

export interface PresetTheme {
  label: string;
  description: string;
  image: string;
  hex: string;
  rgb: string;
  bg: string;
  bgDeep: string;
}

export const PRESETS: Record<PresetKey, PresetTheme> = {
  red: {
    label: 'Red',
    description: 'Red Hive',
    image: presetImages['/assets/preset/red.webp'],
    hex: '#ff5a5a',
    rgb: '255 90 90',
    bg: '#0b0708',
    bgDeep: '#060405',
  },
  blue: {
    label: 'Blue',
    description: 'Blue Hive',
    image: presetImages['/assets/preset/blue.webp'],
    hex: '#4d8dff',
    rgb: '77 141 255',
    bg: '#070a11',
    bgDeep: '#04060b',
  },
  white: {
    label: 'White',
    description: 'White Hive',
    image: presetImages['/assets/preset/white.webp'],
    hex: '#eef1f7',
    rgb: '238 241 247',
    bg: '#0b0c0f',
    bgDeep: '#060708',
  },
};

export const PRESET_OPTIONS: DropdownOption[] = (
  Object.keys(PRESETS) as PresetKey[]
).map((key) => ({
  value: key,
  label: PRESETS[key].label,
  description: PRESETS[key].description,
  image: PRESETS[key].image,
}));


export type DriveKey = 'blue' | 'red' | 'white' | 'glitched';
export type DriveCounts = Record<DriveKey, number>;

export interface DriveDef {
  key: DriveKey;
  label: string;
  image: string;
}

export const DRIVES: DriveDef[] = [
  { key: 'blue', label: 'Blue Drive', image: statImages['/assets/stats/Blue_Drive.webp'] },
  { key: 'red', label: 'Red Drive', image: statImages['/assets/stats/Red_Drive.webp'] },
  { key: 'white', label: 'White Drive', image: statImages['/assets/stats/White_Drive.webp'] },
  {
    key: 'glitched',
    label: 'Glitched Drive',
    image: statImages['/assets/stats/Glitched_Drive.webp'],
  },
];

export type BuyDriveKey = 'red' | 'white' | 'blue';

export const BUY_DRIVE_OPTIONS: DropdownOption[] = [
  { value: 'red', label: 'Red Drive', description: 'Buy & use Red Drives', image: statImages['/assets/stats/Red_Drive.webp'] },
  { value: 'white', label: 'White Drive', description: 'Buy & use White Drives', image: statImages['/assets/stats/White_Drive.webp'] },
  { value: 'blue', label: 'Blue Drive', description: 'Buy & use Blue Drives', image: statImages['/assets/stats/Blue_Drive.webp'] },
];

export const EMPTY_DRIVES: DriveCounts = { blue: 0, red: 0, white: 0, glitched: 0 };


export const FIELDS: DropdownOption[] = [
  { value: 'bamboo', label: 'Bamboo Field', image: fieldImages['/assets/fields/Bamboo.png'] },
  { value: 'blue-flower', label: 'Blue Flower Field', image: fieldImages['/assets/fields/Blue_Flower.png'] },
  { value: 'cactus', label: 'Cactus Field', image: fieldImages['/assets/fields/Cactus.png'] },
  { value: 'clover', label: 'Clover Field', image: fieldImages['/assets/fields/Clover.png'] },
  { value: 'dandelion', label: 'Dandelion Field', image: fieldImages['/assets/fields/Dandelion.png'] },
  { value: 'mountain-top', label: 'Mountain Top Field', image: fieldImages['/assets/fields/Mountain_Top.png'] },
  { value: 'mushroom', label: 'Mushroom Field', image: fieldImages['/assets/fields/Mushroom.png'] },
  { value: 'pine-tree', label: 'Pine Tree Forest', image: fieldImages['/assets/fields/Pine_Tree.png'] },
  { value: 'pineapple', label: 'Pineapple Patch', image: fieldImages['/assets/fields/Pineapple.png'] },
  { value: 'pumpkin', label: 'Pumpkin Patch', image: fieldImages['/assets/fields/Pumpkin.png'] },
  { value: 'rose', label: 'Rose Field', image: fieldImages['/assets/fields/Rose.png'] },
  { value: 'spider', label: 'Spider Field', image: fieldImages['/assets/fields/Spider.png'] },
  { value: 'strawberry', label: 'Strawberry Field', image: fieldImages['/assets/fields/Strawberry.png'] },
  { value: 'sunflower', label: 'Sunflower Field', image: fieldImages['/assets/fields/Sunflower.png'] },
];

export const ALT_FIELD_OPTIONS: DropdownOption[] = [
  { value: 'follow', label: 'Follow main account', description: 'Split unfinished fields with other followers' },
  ...FIELDS,
];

export const FIELD_OPTIONS: DropdownOption[] = FIELDS;


export type AltActivity = 'idle' | 'joining' | 'traveling' | 'gathering' | 'paused' | 'stopping' | 'failed';

export interface AltAccount {
  activity?: AltActivity;
  assigned?: string | null;
  gumdropsSlot?: number;
  id: string;
  name: string;
  field: string;
  transport: Transport;
}

export const INITIAL_ALTS: AltAccount[] = [];


export type WebhookMode = 'webhook' | 'discord-bot';
export type WebhookDisplayMode = 'live' | 'feed';
export type WebhookGroup = 'Run' | 'Progress' | 'Alerts' | 'Verbose & Live';
export type WebhookPresetKey = 'minimal' | 'standard' | 'full';

export const WEBHOOK_EVENTS = [
  { key: 'macroProcess', label: 'Macro Process', group: 'Run', defaultOn: true, defaultPing: false, canPing: true },
  { key: 'runSummary', label: 'Run Summary', group: 'Run', defaultOn: true, defaultPing: false, canPing: true },
  { key: 'rewardScreenshot', label: 'Reward Screenshot', group: 'Run', defaultOn: true, defaultPing: false, canPing: false },
  { key: 'roundCompletes', label: 'Round Completes', group: 'Progress', defaultOn: true, defaultPing: false, canPing: true },
  { key: 'questDetection', label: 'Quest Detection', group: 'Progress', defaultOn: true, defaultPing: false, canPing: true },
  { key: 'cogsReward', label: 'Cog Balance', group: 'Progress', defaultOn: true, defaultPing: false, canPing: true },
  { key: 'digitalBee', label: 'Digital Bee Found', group: 'Progress', defaultOn: true, defaultPing: false, canPing: true },
  { key: 'drives', label: 'Smart Drives', group: 'Progress', defaultOn: true, defaultPing: false, canPing: true },
  { key: 'roboPass', label: 'Robo Pass', group: 'Progress', defaultOn: true, defaultPing: false, canPing: true },
  { key: 'hourlyDrives', label: 'Hourly Drives', group: 'Progress', defaultOn: true, defaultPing: false, canPing: true },
  { key: 'roundFails', label: 'Round Fails', group: 'Alerts', defaultOn: true, defaultPing: true, canPing: true },
  { key: 'unexpectedDeaths', label: 'Unexpected Deaths', group: 'Alerts', defaultOn: true, defaultPing: true, canPing: true },
  { key: 'disconnects', label: 'Disconnects', group: 'Alerts', defaultOn: true, defaultPing: true, canPing: true },
  { key: 'errors', label: 'Errors', group: 'Alerts', defaultOn: true, defaultPing: true, canPing: true },
  { key: 'pathing', label: 'Pathing Updates', group: 'Verbose & Live', defaultOn: false, defaultPing: false, canPing: false },
  { key: 'liveQuest', label: 'Live Quest Image', group: 'Verbose & Live', defaultOn: false, defaultPing: false, canPing: false },
] as const;

export const WEBHOOK_GROUPS: WebhookGroup[] = ['Run', 'Progress', 'Alerts', 'Verbose & Live'];

export type WebhookEventKey = (typeof WEBHOOK_EVENTS)[number]['key'];

export function defaultWebhookEvents(): Record<WebhookEventKey, boolean> {
  return Object.fromEntries(
    WEBHOOK_EVENTS.map((event) => [event.key, event.defaultOn]),
  ) as Record<WebhookEventKey, boolean>;
}

export function defaultWebhookPings(): Record<WebhookEventKey, boolean> {
  return Object.fromEntries(
    WEBHOOK_EVENTS.map((event) => [event.key, event.defaultPing]),
  ) as Record<WebhookEventKey, boolean>;
}

export const WEBHOOK_PRESETS: Record<WebhookPresetKey, { label: string; events: WebhookEventKey[] }> = {
  minimal: {
    label: 'Minimal',
    events: ['runSummary', 'rewardScreenshot', 'roundFails', 'unexpectedDeaths', 'disconnects', 'errors'],
  },
  standard: {
    label: 'Standard',
    events: WEBHOOK_EVENTS.filter((event) => event.defaultOn).map((event) => event.key),
  },
  full: {
    label: 'Full',
    events: WEBHOOK_EVENTS.map((event) => event.key),
  },
};


export const LAUNCH_MODES: DropdownOption[] = [
  { value: 'browser', label: 'Open in browser', description: 'Open VIP link in your default browser' },
  { value: 'deeplink', label: 'Roblox deeplink', description: 'Join directly via roblox:// protocol' },
];

export const MAX_LINES_OPTIONS: DropdownOption[] = ['500', '1000', '5000'].map((n) => ({
  value: n,
  label: `${n} lines`,
}));

export const PAUSE_DELAY_MS = 150;

export function timeStamp(date = new Date()): string {
  return date.toTimeString().slice(0, 8);
}
