import quests from './questPriorities.json';
import { uniquePriorities, type Priorities } from './priorities';

const beeImages = import.meta.glob('/assets/bees/*.png', {
  eager: true,
  query: '?url',
  import: 'default',
}) as Record<string, string>;

export const BEE_ICONS: Record<string, string> = Object.fromEntries(
  Object.entries(beeImages).map(([path, url]) => [
    path.slice(path.lastIndexOf('/') + 1, -4),
    url,
  ]),
);

export const BEE_RARITY_BG: Record<BeeRarity, string> = {
  common: '#ae792f',
  rare: '#dcdde4',
  epic: '#f5d010',
  legendary: '#4bf6e0',
  mythic: '#bda4ff',
  event: '#9eea6a',
};

export type RbcRarity = 'common' | 'rare' | 'epic' | 'legendary';
export type BeeRarity = 'common' | 'rare' | 'epic' | 'legendary' | 'mythic' | 'event';
export type BeeColor = 'colorless' | 'red' | 'blue';

export interface RbcUpgradeDef {
  id: string;
  name: string;
  rarity: RbcRarity;
  cap: number;
  effect: string;
  defaultPriority: number;
}

export interface RbcBeeDef {
  id: string;
  name: string;
  rarity: BeeRarity;
  color: BeeColor;
  defaultRedPriority: number;
  defaultBluePriority: number;
}

export const RBC_UPGRADES: RbcUpgradeDef[] = [
  { id: 'botnet', name: 'Botnet', rarity: 'common', cap: 1, effect: '+25% Bee Gather Pollen, +1 Cogs/Round', defaultPriority: 82 },
  { id: 'credit', name: 'Credit', rarity: 'common', cap: 3, effect: '+2 Cogs/Round', defaultPriority: 77 },
  { id: 'defragment', name: 'Defragment', rarity: 'common', cap: 10, effect: 'x1.5 Capacity, x0.9 Critical Power', defaultPriority: 33 },
  { id: 'homepage', name: 'Homepage', rarity: 'common', cap: 10, effect: 'x1.25 Sunflower, Dandelion, Mushroom, Blue Flower Pollen', defaultPriority: 44 },
  { id: 'iterate', name: 'Iterate', rarity: 'common', cap: 100, effect: 'x1.05 Pollen', defaultPriority: 70 },
  { id: 'overfit-blue', name: 'Overfit: Blue', rarity: 'common', cap: 10, effect: 'x1.25 Blue Pollen, x0.95 Player Movespeed, -5% Bee Movespeed', defaultPriority: 39 },
  { id: 'overfit-red', name: 'Overfit: Red', rarity: 'common', cap: 10, effect: 'x1.25 Red Pollen, x0.9 Capacity', defaultPriority: 38 },
  { id: 'overfit-white', name: 'Overfit: White', rarity: 'common', cap: 10, effect: 'x1.25 White Pollen, x0.9 Convert Rate', defaultPriority: 37 },
  { id: 'sharpen', name: 'Sharpen', rarity: 'common', cap: 10, effect: 'x1.2 Bee Attack, x0.9 Capacity', defaultPriority: 51 },

  { id: 'apm', name: 'APM', rarity: 'rare', cap: 1, effect: 'Focus tokens grant x1.03 Tool Pollen & Collector Speed (max 10x)', defaultPriority: 65 },
  { id: 'blue-screen', name: 'Blue Screen', rarity: 'rare', cap: 1, effect: 'Blue Boost grants x1.03 Attack & Blue Bee Attack (max 10x)', defaultPriority: 69 },
  { id: 'crypto', name: 'Crypto', rarity: 'rare', cap: 3, effect: '+3 Cogs/Round, x0.8 Pollen, x0.8 Capacity', defaultPriority: 50 },
  { id: 'commit', name: 'Commit', rarity: 'rare', cap: 2, effect: '+5% Crit Chance, -10% Instant Conversion', defaultPriority: 41 },
  { id: 'dynamo', name: 'Dynamo', rarity: 'rare', cap: 10, effect: 'x1.25 Bomb Pollen, x0.9 Bee Gather Pollen', defaultPriority: 48 },
  { id: 'equalize', name: 'Equalize', rarity: 'rare', cap: 1, effect: '+1 Bee Attack, x1.25 Ungifted Bee Attack', defaultPriority: 59 },
  { id: 'expansion', name: 'Expansion', rarity: 'rare', cap: 100, effect: 'x1.25 Capacity', defaultPriority: 73 },
  { id: 'gpu', name: 'GPU', rarity: 'rare', cap: 3, effect: 'x1.25 Pollen, -4 Cogs/Round', defaultPriority: 54 },
  { id: 'multithread', name: 'Multithread', rarity: 'rare', cap: 1, effect: 'All Ability Tokens can spawn During Battle, -1 Cogs/Round', defaultPriority: 86 },
  { id: 'nullify', name: 'Nullify', rarity: 'rare', cap: 2, effect: 'x1.5 Critical Power, x0.8 Pollen', defaultPriority: 34 },
  { id: 'outsource', name: 'Outsource', rarity: 'rare', cap: 3, effect: 'x1.5 Bee Gather Pollen, x0.85 Tool Pollen', defaultPriority: 36 },
  { id: 'ram', name: 'RAM', rarity: 'rare', cap: 10, effect: '+75,000 Capacity, +1 Cogs/Round', defaultPriority: 85 },
  { id: 'router', name: 'Router', rarity: 'rare', cap: 10, effect: 'x1.3 Strawberry, Spider, Bamboo, Pineapple Pollen', defaultPriority: 64 },
  { id: 'saturate', name: 'Saturate', rarity: 'rare', cap: 3, effect: 'x1.25 Blue & Colorless Bee Attack, x0.8 Red Bee Attack', defaultPriority: 49 },
  { id: 'ssd-blue', name: 'SSD: Blue', rarity: 'rare', cap: 3, effect: 'x2 Blue Field Capacity, x1.5 Blue Convert, -3% Crit Chance', defaultPriority: 47 },
  { id: 'ssd-red', name: 'SSD: Red', rarity: 'rare', cap: 3, effect: 'x2 Red Field Capacity, x1.5 Red Convert, x0.75 Bomb Pollen', defaultPriority: 46 },
  { id: 'ssd-white', name: 'SSD: White', rarity: 'rare', cap: 3, effect: 'x2 White Field Capacity, x1.5 Colorless Convert, x0.8 Attack', defaultPriority: 45 },
  { id: 'subscribe', name: 'Subscribe', rarity: 'rare', cap: 1, effect: '+1 Cogs/Round, x1.1 Event Bee Pollen', defaultPriority: 79 },
  { id: 'virus', name: 'Virus', rarity: 'rare', cap: 3, effect: '+1 Bee Attack, +1% Crit Chance, x0.9 Pollen', defaultPriority: 43 },
  { id: 'vpn', name: 'VPN', rarity: 'rare', cap: 3, effect: '+10% Dodge Chance', defaultPriority: 52 },

  { id: 'bandwidth', name: 'Bandwidth', rarity: 'epic', cap: 1, effect: 'x1.25 Hive Convert, x1.1 Mark Pollen, x3 Crimson/Cobalt Pollen', defaultPriority: 75 },
  { id: 'base-15', name: 'Base-15', rarity: 'epic', cap: 10, effect: 'x1.25 Cactus, Pumpkin, Pine Tree, Rose Pollen', defaultPriority: 81 },
  { id: 'beebay', name: 'beeBay', rarity: 'epic', cap: 1, effect: '+1 Option When Choosing Bees, +1 Cogs/Round', defaultPriority: 91 },
  { id: 'client-side', name: 'Client-Side', rarity: 'epic', cap: 1, effect: 'x1.25 Player Movespeed, x1.25 Tool Pollen, x0.75 Convert Rate', defaultPriority: 56 },
  { id: 'demarcate', name: 'Demarcate', rarity: 'epic', cap: 1, effect: 'Mark tokens grant x1.03 Crit Power for 15s (max 10x)', defaultPriority: 61 },
  { id: 'f5', name: 'F5', rarity: 'epic', cap: 1, effect: '+1 Quest Reroll, -3 Cogs/Round', defaultPriority: 76 },
  { id: 'fission', name: 'Fission', rarity: 'epic', cap: 1, effect: 'x4 Bomb Pollen, +1 Cogs/Round, +1 Attack, x0.75 Pollen', defaultPriority: 68 },
  { id: 'fov', name: 'FOV', rarity: 'epic', cap: 1, effect: '+1 Option When Choosing Upgrades, -2% Crit Chance', defaultPriority: 89 },
  { id: 'furnace', name: 'Furnace', rarity: 'epic', cap: 1, effect: 'x1.5 Flame Pollen, Duration & Damage, -4 Cogs/Round', defaultPriority: 67 },
  { id: 'hdd', name: 'HDD', rarity: 'epic', cap: 1, effect: 'x3 Capacity, x4 Hive Convert, x0 Instant Conversion', defaultPriority: 20 },
  { id: 'inject', name: 'Inject', rarity: 'epic', cap: 1, effect: '+2 Blue Bee Attack, +1 Colorless Attack, x1.25 Impale Damage', defaultPriority: 78 },
  { id: 'invert', name: 'Invert', rarity: 'epic', cap: 1, effect: 'Bubbles collect x4 Red Flowers; Flames collect x4 Blue Flowers', defaultPriority: 72 },
  { id: 'malware', name: 'Malware', rarity: 'epic', cap: 3, effect: '+3 Bee Attack, x0.75 Capacity & Convert Rate', defaultPriority: 35 },
  { id: 'nft', name: 'NFT', rarity: 'epic', cap: 1, effect: '+4 Cogs/Round, -3 Bee Attack', defaultPriority: 58 },
  { id: 'normalize', name: 'Normalize', rarity: 'epic', cap: 1, effect: 'x2 Pollen, x2 Bee Attack, x0 Critical Chance', defaultPriority: 32 },
  { id: 'pop-up', name: 'Pop-Up', rarity: 'epic', cap: 1, effect: 'x2 Bubble Pollen, x1.5 Lifespan, +3 Blue Attack, -4 Cogs/Round', defaultPriority: 74 },
  { id: 'proxy', name: 'Proxy', rarity: 'epic', cap: 1, effect: 'Haste tokens grant +2% Dodge Chance for 20s (max 10x)', defaultPriority: 53 },
  { id: 'refractor', name: 'Refractor', rarity: 'epic', cap: 10, effect: 'x1.1 Bee Ability Pollen, x0.9 Convert Rate', defaultPriority: 63 },
  { id: 'respec-blue', name: 'Respec: Blue', rarity: 'epic', cap: 2, effect: 'x0.6 Blue Pollen, x1.25 White & Red Pollen', defaultPriority: 15 },
  { id: 'respec-red', name: 'Respec: Red', rarity: 'epic', cap: 2, effect: 'x0.6 Red Pollen, x1.25 Blue & White Pollen', defaultPriority: 14 },
  { id: 'respec-white', name: 'Respec: White', rarity: 'epic', cap: 2, effect: 'x0.6 White Pollen, x1.25 Blue & Red Pollen', defaultPriority: 13 },
  { id: 'rgb', name: 'RGB', rarity: 'epic', cap: 1, effect: '+1% Crit Chance, x1.25 Flame & Bubble Pollen, x0.8 Bee Gather', defaultPriority: 57 },
  { id: 'synchronize', name: 'Synchronize', rarity: 'epic', cap: 1, effect: 'x1.2 Bomb Power, Red & Blue Bomb Sync always active', defaultPriority: 66 },
  { id: 'torrent', name: 'Torrent', rarity: 'epic', cap: 1, effect: '+10% Instant Conversion, x1.5 Tornado & Beamstorm Pollen', defaultPriority: 71 },
  { id: 'trojan', name: 'Trojan', rarity: 'epic', cap: 10, effect: 'x1.25 Bee Attack, -10% Bee Movespeed', defaultPriority: 40 },
  { id: 'network', name: 'Network', rarity: 'epic', cap: 1, effect: 'x1.25 Mark Duration, x1.5 Convert Rate, x0.75 Bee Attack', defaultPriority: 42 },
  { id: 'white-noise', name: 'White Noise', rarity: 'epic', cap: 1, effect: 'x1.1 White Pollen, x1.5 Buzz Bomb Pollen, -1 Cogs/Round', defaultPriority: 55 },
  { id: 'virtual-pet', name: 'Virtual Pet', rarity: 'epic', cap: 1, effect: '+10% Bee Movespeed, x1.5 Scratch & x3 Fetch Pollen', defaultPriority: 60 },

  { id: 'bluetooth', name: 'Bluetooth', rarity: 'legendary', cap: 1, effect: 'x2 Blue Bee Attack, x1.25 Blue Pollen', defaultPriority: 94 },
  { id: 'bruteforce', name: 'Bruteforce', rarity: 'legendary', cap: 1, effect: '+6% Super-Crit Chance, x1.25 Red Pollen', defaultPriority: 93 },
  { id: 'codec', name: 'Codec', rarity: 'legendary', cap: 1, effect: '+20% Instant Conversion, x0.8 Attack', defaultPriority: 62 },
  { id: 'corrupt', name: 'Corrupt', rarity: 'legendary', cap: 1, effect: '+1% Ability Duplication Chance, x2 Duped Ability Pollen', defaultPriority: 96 },
  { id: 'fluid-simulation', name: 'Fluid Simulation', rarity: 'legendary', cap: 1, effect: 'x1.25 Goo, x1.25 White Pollen', defaultPriority: 84 },
  { id: 'optimize', name: 'Optimize', rarity: 'legendary', cap: 25, effect: 'x1.1 Pollen, x1.1 Convert Rate, x1.1 Capacity', defaultPriority: 97 },
  { id: 'overclock', name: 'Overclock', rarity: 'legendary', cap: 1, effect: '+10% Bee Movespeed & Ability Rate, x0.75 Capacity', defaultPriority: 80 },
  { id: 'pseudo-rng', name: 'Pseudo-RNG', rarity: 'legendary', cap: 1, effect: '+3% Crit Chance, x1.25 Super-Crit Power, x2 Clover Pollen', defaultPriority: 88 },
  { id: 'reboot', name: 'Reboot', rarity: 'legendary', cap: 1, effect: '+1 Quest Reroll', defaultPriority: 90 },
  { id: 'stack-overflow', name: 'Stack Overflow', rarity: 'legendary', cap: 1, effect: '+10 Cogs/Round, x0.75 Movespeed, -25% Bee Movespeed', defaultPriority: 95 },
  { id: 'the-cloud', name: 'The Cloud', rarity: 'legendary', cap: 3, effect: 'x2.5 Capacity', defaultPriority: 83 },
  { id: 'wifi', name: 'Wifi', rarity: 'legendary', cap: 10, effect: 'x1.5 Stump, Mountain Top, Coconut, Pepper Pollen', defaultPriority: 87 },
];

export const RBC_BEES: RbcBeeDef[] = [
  { id: 'digital', name: 'Digital Bee', rarity: 'event', color: 'colorless', defaultRedPriority: 100, defaultBluePriority: 100 },
  { id: 'bear', name: 'Bear Bee', rarity: 'event', color: 'colorless', defaultRedPriority: 99, defaultBluePriority: 98 },
  { id: 'vicious', name: 'Vicious Bee', rarity: 'event', color: 'blue', defaultRedPriority: 90, defaultBluePriority: 96 },
  { id: 'tabby', name: 'Tabby Bee', rarity: 'event', color: 'colorless', defaultRedPriority: 98, defaultBluePriority: 94 },
  { id: 'windy', name: 'Windy Bee', rarity: 'event', color: 'colorless', defaultRedPriority: 70, defaultBluePriority: 86 },
  { id: 'gummy', name: 'Gummy Bee', rarity: 'event', color: 'colorless', defaultRedPriority: 74, defaultBluePriority: 76 },
  { id: 'festive', name: 'Festive Bee', rarity: 'event', color: 'red', defaultRedPriority: 78, defaultBluePriority: 68 },
  { id: 'crimson', name: 'Crimson Bee', rarity: 'event', color: 'red', defaultRedPriority: 82, defaultBluePriority: 42 },
  { id: 'cobalt', name: 'Cobalt Bee', rarity: 'event', color: 'blue', defaultRedPriority: 42, defaultBluePriority: 81 },
  { id: 'photon', name: 'Photon Bee', rarity: 'event', color: 'colorless', defaultRedPriority: 72, defaultBluePriority: 72 },
  { id: 'puppy', name: 'Puppy Bee', rarity: 'event', color: 'colorless', defaultRedPriority: 30, defaultBluePriority: 30 },

  { id: 'precise', name: 'Precise Bee', rarity: 'mythic', color: 'red', defaultRedPriority: 96, defaultBluePriority: 52 },
  { id: 'spicy', name: 'Spicy Bee', rarity: 'mythic', color: 'red', defaultRedPriority: 84, defaultBluePriority: 24 },
  { id: 'vector', name: 'Vector Bee', rarity: 'mythic', color: 'colorless', defaultRedPriority: 83, defaultBluePriority: 36 },
  { id: 'buoyant', name: 'Buoyant Bee', rarity: 'mythic', color: 'blue', defaultRedPriority: 34, defaultBluePriority: 83 },
  { id: 'tadpole', name: 'Tadpole Bee', rarity: 'mythic', color: 'blue', defaultRedPriority: 62, defaultBluePriority: 80 },
  { id: 'fuzzy', name: 'Fuzzy Bee', rarity: 'mythic', color: 'colorless', defaultRedPriority: 76, defaultBluePriority: 78 },

  { id: 'music', name: 'Music Bee', rarity: 'legendary', color: 'colorless', defaultRedPriority: 68, defaultBluePriority: 74 },
  { id: 'carpenter', name: 'Carpenter Bee', rarity: 'legendary', color: 'colorless', defaultRedPriority: 66, defaultBluePriority: 56 },
  { id: 'baby', name: 'Baby Bee', rarity: 'legendary', color: 'colorless', defaultRedPriority: 64, defaultBluePriority: 64 },
  { id: 'lion', name: 'Lion Bee', rarity: 'legendary', color: 'colorless', defaultRedPriority: 54, defaultBluePriority: 54 },
  { id: 'ninja', name: 'Ninja Bee', rarity: 'legendary', color: 'blue', defaultRedPriority: 48, defaultBluePriority: 66 },
  { id: 'diamond', name: 'Diamond Bee', rarity: 'legendary', color: 'blue', defaultRedPriority: 36, defaultBluePriority: 70 },
  { id: 'demon', name: 'Demon Bee', rarity: 'legendary', color: 'red', defaultRedPriority: 56, defaultBluePriority: 20 },
  { id: 'shy', name: 'Shy Bee', rarity: 'legendary', color: 'red', defaultRedPriority: 58, defaultBluePriority: 28 },

  { id: 'rage', name: 'Rage Bee', rarity: 'epic', color: 'red', defaultRedPriority: 60, defaultBluePriority: 88 },
  { id: 'commander', name: 'Commander Bee', rarity: 'epic', color: 'colorless', defaultRedPriority: 44, defaultBluePriority: 44 },
  { id: 'bubble', name: 'Bubble Bee', rarity: 'epic', color: 'blue', defaultRedPriority: 26, defaultBluePriority: 85 },
  { id: 'bucko', name: 'Bucko Bee', rarity: 'epic', color: 'blue', defaultRedPriority: 28, defaultBluePriority: 67 },
  { id: 'frosty', name: 'Frosty Bee', rarity: 'epic', color: 'blue', defaultRedPriority: 24, defaultBluePriority: 62 },
  { id: 'riley', name: 'Riley Bee', rarity: 'epic', color: 'red', defaultRedPriority: 52, defaultBluePriority: 22 },
  { id: 'fire', name: 'Fire Bee', rarity: 'epic', color: 'red', defaultRedPriority: 50, defaultBluePriority: 18 },
  { id: 'shocked', name: 'Shocked Bee', rarity: 'epic', color: 'colorless', defaultRedPriority: 46, defaultBluePriority: 48 },
  { id: 'exhausted', name: 'Exhausted Bee', rarity: 'epic', color: 'colorless', defaultRedPriority: 38, defaultBluePriority: 38 },
  { id: 'honey', name: 'Honey Bee', rarity: 'epic', color: 'colorless', defaultRedPriority: 32, defaultBluePriority: 32 },
  { id: 'demo', name: 'Demo Bee', rarity: 'epic', color: 'colorless', defaultRedPriority: 1, defaultBluePriority: 1 },

  { id: 'hasty', name: 'Hasty Bee', rarity: 'rare', color: 'colorless', defaultRedPriority: 81, defaultBluePriority: 34 },
  { id: 'looker', name: 'Looker Bee', rarity: 'rare', color: 'colorless', defaultRedPriority: 40, defaultBluePriority: 41 },
  { id: 'brave', name: 'Brave Bee', rarity: 'rare', color: 'colorless', defaultRedPriority: 45, defaultBluePriority: 82 },
  { id: 'cool', name: 'Cool Bee', rarity: 'rare', color: 'blue', defaultRedPriority: 20, defaultBluePriority: 58 },
  { id: 'bumble', name: 'Bumble Bee', rarity: 'rare', color: 'blue', defaultRedPriority: 18, defaultBluePriority: 55 },
  { id: 'rad', name: 'Rad Bee', rarity: 'rare', color: 'red', defaultRedPriority: 47, defaultBluePriority: 16 },
  { id: 'rascal', name: 'Rascal Bee', rarity: 'rare', color: 'red', defaultRedPriority: 43, defaultBluePriority: 14 },
  { id: 'bomber', name: 'Bomber Bee', rarity: 'rare', color: 'colorless', defaultRedPriority: 33, defaultBluePriority: 40 },
  { id: 'stubborn', name: 'Stubborn Bee', rarity: 'rare', color: 'colorless', defaultRedPriority: 35, defaultBluePriority: 35 },

  { id: 'basic', name: 'Basic Bee', rarity: 'common', color: 'colorless', defaultRedPriority: 97, defaultBluePriority: 84 },
];

export function questScores(profile: string, saved: Priorities = {}) {
  return uniquePriorities(Object.fromEntries(quests.map((q) => [
    q.id, saved[q.id] ?? (profile === 'red' ? q.red : q.blue),
  ])));
}

export function defaultBeePriorities(preset: 'red' | 'blue' | 'white'): Record<string, number> {
  const useRed = preset === 'red';
  return Object.fromEntries(
    RBC_BEES.map((bee) => [
      bee.id,
      useRed ? bee.defaultRedPriority : bee.defaultBluePriority,
    ]),
  );
}

export interface UpgradeRule {
  enabled: boolean;
  lockNextRound: boolean;
  priority: number;
}

const COG_UPGRADE_IDS = new Set([
  'stack-overflow',
  'beebay',
  'ram',
  'botnet',
  'subscribe',
  'credit',
  'fission',
  'nft',
  'crypto',
]);

const DEFAULT_UPGRADE_TOGGLES: Record<string, { enabled: boolean; lockNextRound: boolean }> = {
  botnet: { enabled: true, lockNextRound: false },
  credit: { enabled: true, lockNextRound: true },
};

export const isCogUpgrade = (id: string) => COG_UPGRADE_IDS.has(id);

export function upgradeScores(rules: Record<string, UpgradeRule>): Priorities {
  return Object.fromEntries(RBC_UPGRADES.map(({ id }) => [id, rules[id].priority]));
}

export function withUpgradeScores(rules: Record<string, UpgradeRule>, scores: Priorities) {
  return Object.fromEntries(
    Object.entries(rules).map(([id, rule]) => [id, { ...rule, priority: scores[id] }]),
  );
}

export function defaultUpgradeRules(): Record<string, UpgradeRule> {
  const rules = Object.fromEntries(
    RBC_UPGRADES.map((upg) => {
      const toggles = DEFAULT_UPGRADE_TOGGLES[upg.id];
      return [
        upg.id,
        {
          enabled: toggles?.enabled ?? false,
          lockNextRound: toggles?.lockNextRound ?? false,
          priority: upg.defaultPriority,
        },
      ];
    }),
  );
  return withUpgradeScores(rules, uniquePriorities(upgradeScores(rules)));
}
