import { useState } from 'react';
import { ChevronLeft, ChevronRight, Cpu, Crown, ListOrdered, MapPin, RotateCcw, Search, Skull, SkipForward, Sparkles } from 'lucide-react';
import quests from '../questPriorities.json';
import { BUY_DRIVE_OPTIONS, FIELD_OPTIONS, GUMDROP_SLOTS, type BuyDriveKey, type PresetKey } from '../data';
import {
  BEE_ICONS,
  BEE_RARITY_BG,
  isCogUpgrade,
  RBC_BEES,
  RBC_UPGRADES,
  upgradeScores,
  type BeeRarity,
  type RbcRarity,
  type UpgradeRule,
} from '../rbcData';
import gumdropsIcon from '../../assets/Gumdrops.webp';
import cactusFieldIcon from '../../assets/fields/Cactus.png';
import ladybugIcon from '../../assets/rbc/ladybug.webp';
import roboPassIcon from '../../assets/rbc/robo_pass.webp';
import stingerIcon from '../../assets/rbc/stinger.webp';
import ticketIcon from '../../assets/rbc/ticket.webp';
import redBoostIcon from '../../assets/rbc/red_boost.webp';
import blueBoostIcon from '../../assets/rbc/blue_boost.webp';
import whiteBoostIcon from '../../assets/rbc/white_boost.webp';
import fieldDiceIcon from '../../assets/rbc/field_dice.webp';
import honeyTokenIcon from '../../assets/rbc/honey_token.webp';
import pollenHazeIcon from '../../assets/rbc/pollen_haze.webp';
import { CheckField } from './Controls';
import { Dropdown } from './Dropdown';
import { PriorityList } from './PriorityList';
import type { Priorities } from '../priorities';

type RbcSubTab = 'general' | 'quests' | 'bees' | 'upgrades';

interface RbcTabProps {
  preset: PresetKey;
  buyPasses: boolean;
  onBuyPasses: (value: boolean) => void;
  collectPass: boolean;
  onCollectPass: (value: boolean) => void;
  killMobsBeforeRun: boolean;
  onKillMobsBeforeRun: (value: boolean) => void;
  ground: boolean;
  rerollR10Red: boolean;
  useR10Stingers: boolean;
  saveRoofScreenshots: boolean;
  onSaveRoofScreenshots: (value: boolean) => void;
  onRerollR10Red: (value: boolean) => void;
  onUseR10Stingers: (value: boolean) => void;
  stingersSlot: number;
  onStingersSlot: (value: number) => void;
  combatOverlay: boolean;
  onCombatOverlay: (value: boolean) => void;
  resumeRound: number;
  onResumeRound: (value: number) => void;
  gumdropsSlot: number;
  syncAltGumdrops: boolean;
  onSyncAltGumdrops: (value: boolean) => void;
  driveToBuy: BuyDriveKey;
  favFieldRed: string;
  favFieldBlue: string;
  favFieldWhite: string;
  onFavFieldRed: (value: string) => void;
  onFavFieldBlue: (value: string) => void;
  onFavFieldWhite: (value: string) => void;
  questPriorities: Record<string, number>;
  onQuestPriorities: (scores: Priorities) => void;
  onResetQuests: () => void;
  beePriorities: Record<string, number>;
  upgradeRules: Record<string, UpgradeRule>;
  onGumdropsSlot: (value: number) => void;
  onDriveToBuy: (value: BuyDriveKey) => void;
  onBeePriorities: (scores: Priorities) => void;
  onUpgradePriorities: (scores: Priorities) => void;
  onUpgradeRule: (id: string, patch: Partial<UpgradeRule>) => void;
  onResetBees: () => void;
  onResetUpgrades: () => void;
}

const BEE_RARITIES: ('all' | BeeRarity)[] = [
  'all',
  'event',
  'mythic',
  'legendary',
  'epic',
  'rare',
  'common',
];

const UPGRADE_RARITIES: ('all' | RbcRarity)[] = [
  'all',
  'legendary',
  'epic',
  'rare',
  'common',
];

const QUEST_FIELD_KEY: Record<string, string> = {
  bamb: 'bamboo',
  bff: 'blue-flower',
  cac: 'cactus',
  clov: 'clover',
  dand: 'dandelion',
  mtp: 'mountain-top',
  mush: 'mushroom',
  pine: 'pine-tree',
  pinap: 'pineapple',
  pump: 'pumpkin',
  rose: 'rose',
  spid: 'spider',
  straw: 'strawberry',
  sunf: 'sunflower',
};

const COLOR_BOOST_ICON: Record<'red' | 'blue' | 'white', string> = {
  red: redBoostIcon,
  blue: blueBoostIcon,
  white: whiteBoostIcon,
};

function QuestIcon({ id }: { id: string }) {
  const colors = id.split(' ').filter((c): c is 'red' | 'blue' | 'white' =>
    c === 'red' || c === 'blue' || c === 'white',
  );
  if (colors.length) {
    const size = colors.length === 1 ? 18 : colors.length === 2 ? 14 : 12;
    return (
      <span className="quest-icon" aria-hidden="true">
        {colors.map((color) => (
          <img
            key={color}
            src={COLOR_BOOST_ICON[color]}
            alt=""
            className="quest-boost-icon"
            style={{ width: size, height: size }}
            draggable={false}
          />
        ))}
      </span>
    );
  }
  const fieldKey = QUEST_FIELD_KEY[id];
  const fieldIcon = fieldKey ? FIELD_OPTIONS.find((f) => f.value === fieldKey)?.image : undefined;
  if (fieldIcon) {
    return (
      <span className="quest-icon" aria-hidden="true">
        <img src={fieldIcon} alt="" className="quest-game-icon" draggable={false} />
      </span>
    );
  }
  const staticIcon =
    id === 'honey' ? honeyTokenIcon :
    id === 'pollen' ? pollenHazeIcon :
    id === 'mixed' ? fieldDiceIcon :
    undefined;
  if (staticIcon) {
    return (
      <span className="quest-icon" aria-hidden="true">
        <img src={staticIcon} alt="" className="option-game-icon" draggable={false} />
      </span>
    );
  }
  return (
    <span className="quest-icon" aria-hidden="true">
      <MapPin size={16} />
    </span>
  );
}

export function RbcTab({
  preset,
  buyPasses,
  onBuyPasses,
  collectPass,
  onCollectPass,
  killMobsBeforeRun,
  onKillMobsBeforeRun,
  ground,
  rerollR10Red,
  useR10Stingers,
  saveRoofScreenshots,
  onSaveRoofScreenshots,
  onRerollR10Red,
  onUseR10Stingers,
  stingersSlot,
  onStingersSlot,
  combatOverlay,
  onCombatOverlay,
  resumeRound,
  onResumeRound,
  gumdropsSlot,
  syncAltGumdrops,
  onSyncAltGumdrops,
  driveToBuy,
  favFieldRed,
  favFieldBlue,
  favFieldWhite,
  onFavFieldRed,
  onFavFieldBlue,
  onFavFieldWhite,
  questPriorities,
  onQuestPriorities,
  onResetQuests,
  beePriorities,
  upgradeRules,
  onGumdropsSlot,
  onDriveToBuy,
  onBeePriorities,
  onUpgradePriorities,
  onUpgradeRule,
  onResetBees,
  onResetUpgrades,
}: RbcTabProps) {
  const [subTab, setSubTab] = useState<RbcSubTab>('general');
  const redQuests = preset === 'red';
  const [questSearch, setQuestSearch] = useState('');
  const [beeSearch, setBeeSearch] = useState('');
  const [beeRarity, setBeeRarity] = useState<'all' | BeeRarity>('all');
  const [upgSearch, setUpgSearch] = useState('');
  const [upgRarity, setUpgRarity] = useState<'all' | RbcRarity>('all');

  const questQuery = questSearch.trim().toLowerCase();
  const beeQuery = beeSearch.trim().toLowerCase();
  const upgradeQuery = upgSearch.trim().toLowerCase();
  const filteredBees = RBC_BEES.filter((b) =>
    (beeRarity === 'all' || b.rarity === beeRarity) &&
    (b.name.toLowerCase().includes(beeQuery) || b.color.includes(beeQuery)),
  );
  const filteredUpgrades = RBC_UPGRADES.filter((u) =>
    (upgRarity === 'all' || u.rarity === upgRarity) &&
    (u.name.toLowerCase().includes(upgradeQuery) || u.effect.toLowerCase().includes(upgradeQuery)),
  );

  const selectedDriveIcon = BUY_DRIVE_OPTIONS.find((option) => option.value === driveToBuy)?.image;

  return (
    <div className={`tab-page${subTab !== 'general' ? ' tab-page-fill' : ''}`}>
      <div className="subbar">
        <div className="segmented segmented-wide" role="tablist" aria-label="RBC sections">
          <button
            type="button"
            role="tab"
            aria-selected={subTab === 'general'}
            className={`segment${subTab === 'general' ? ' is-active' : ''}`}
            onClick={() => setSubTab('general')}
          >
            <Crown size={13} />
            General
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={subTab === 'quests'}
            className={`segment${subTab === 'quests' ? ' is-active' : ''}`}
            onClick={() => setSubTab('quests')}
          >
            <ListOrdered size={13} />
            Quests
            <span className="segment-count">{quests.length}</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={subTab === 'bees'}
            className={`segment${subTab === 'bees' ? ' is-active' : ''}`}
            onClick={() => setSubTab('bees')}
          >
            <Sparkles size={13} />
            Bees
            <span className="segment-count">{RBC_BEES.length}</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={subTab === 'upgrades'}
            className={`segment${subTab === 'upgrades' ? ' is-active' : ''}`}
            onClick={() => setSubTab('upgrades')}
          >
            <Cpu size={13} />
            Upgrades
            <span className="segment-count">{RBC_UPGRADES.length}</span>
          </button>
        </div>
      </div>

      {subTab === 'general' && (
        <div className="rbc-grid">
          <section className="panel option-card" aria-label="Mob Runs">
            <div className="option-head">
              <img src={ladybugIcon} alt="" className="option-game-icon" draggable={false} />
              <h3>Mob Runs</h3>
            </div>
            <CheckField
              label="Kill mobs before run"
              checked={killMobsBeforeRun}
              onChange={onKillMobsBeforeRun}
            />
          </section>

          <section className="panel option-card" aria-label="Cogmower Detection">
            <div className="option-head">
              <Skull size={14} className="option-inline-icon" aria-hidden="true" />
              <h3>Cogmower Detection</h3>
            </div>
            <p className="panel-sub">{ground ? 'Active · Round 10 available' : 'Off · Round 10 requires model/best.onnx'}</p>
          </section>

          <section className="panel option-card" aria-label="Gumdrops Slot">
            <div className="option-head">
              <img src={gumdropsIcon} alt="" className="option-game-icon" draggable={false} />
              <h3>Gumdrops Slot</h3>
              <Dropdown
                ariaLabel="Gumdrops Slot"
                className="gumdrop-slot option-head-control"
                value={String(gumdropsSlot)}
                options={GUMDROP_SLOTS}
                onChange={(value) => onGumdropsSlot(Number(value))}
                variant="small"
              />
            </div>
            <CheckField
              label="Sync gumdrops with alts"
              checked={syncAltGumdrops}
              onChange={onSyncAltGumdrops}
            />
          </section>

          {redQuests && (
            <section className="panel option-card" aria-label="Reroll R10 for Red Pollen">
              <div className="option-head">
                <img src={redBoostIcon} alt="" className="option-game-icon" draggable={false} />
                <h3>Reroll R10 for Red Pollen</h3>
              </div>
              <CheckField
                label={rerollR10Red ? 'Enabled' : 'Disabled'}
                disabled={!ground} checked={ground && rerollR10Red}
                onChange={onRerollR10Red}
              />
            </section>
          )}

          <section className="panel option-card" aria-label="Round 10 Stingers">
            <div className="option-head">
              <img src={stingerIcon} alt="" className="option-game-icon" draggable={false} />
              <h3>R10 Stingers</h3>
              <Dropdown
                ariaLabel="Stingers Slot"
                disabled={!ground}
                className="gumdrop-slot option-head-control"
                value={String(stingersSlot)}
                options={GUMDROP_SLOTS}
                onChange={(value) => onStingersSlot(Number(value))}
                variant="small"
              />
            </div>
            <CheckField
              label="Use stingers in R10"
              disabled={!ground} checked={ground && useR10Stingers}
              onChange={onUseR10Stingers}
            />
          </section>

          <section className="panel option-card" aria-label="R10 combat overlay">
            <div className="option-head">
              <Skull size={14} className="option-inline-icon" aria-hidden="true" />
              <h3>R10 combat overlay</h3>
            </div>
            <CheckField label="Show targets and movement" disabled={!ground} checked={ground && combatOverlay} onChange={onCombatOverlay} />
          </section>

          {import.meta.env.DEV && (
            <section className="panel option-card" aria-label="Cactus screenshots">
              <div className="option-head">
                <img src={cactusFieldIcon} alt="" className="option-game-icon" draggable={false} />
                <h3>R10 Cactus scan</h3>
              </div>
              <CheckField
                label="Save Cactus screenshots"
                disabled={!ground} checked={ground && saveRoofScreenshots}
                onChange={onSaveRoofScreenshots}
              />
            </section>
          )}

          <section className="panel option-card" aria-label="Start from round">
            <div className="option-head">
              <SkipForward size={14} className="option-inline-icon" aria-hidden="true" />
              <h3>Start from round</h3>
            </div>
            <div className="option-inline-row">
              <div className="control slot-stepper" role="group" aria-label="Start from round">
                <button
                  type="button"
                  aria-label="Previous start round"
                  disabled={resumeRound <= 0}
                  onClick={() => onResumeRound(Math.max(0, resumeRound - 1))}
                >
                  <ChevronLeft size={14} />
                </button>
                <output aria-live="polite">{resumeRound === 0 ? 'Off' : resumeRound}</output>
                <button
                  type="button"
                  aria-label="Next start round"
                  disabled={resumeRound >= (ground ? 25 : 9)}
                  onClick={() => onResumeRound(Math.min(ground ? 25 : 9, resumeRound + 1))}
                >
                  <ChevronRight size={14} />
                </button>
              </div>
              {resumeRound > 0 && (
                <button type="button" className="btn btn-ghost" onClick={() => onResumeRound(0)}>
                  Reset
                </button>
              )}
            </div>
          </section>

          <section className="panel option-card" aria-label="Collect Robo Pass">
            <div className="option-head">
              <img src={roboPassIcon} alt="" className="option-game-icon" draggable={false} />
              <h3>Collect Robo Pass</h3>
            </div>
            <CheckField checked={collectPass} onChange={onCollectPass} label={collectPass ? 'Enabled' : 'Disabled'} />
          </section>

          <section className="panel option-card" aria-label="Buy Robo Passes when missing">
            <div className="option-head">
              <img src={ticketIcon} alt="" className="option-game-icon" draggable={false} />
              <h3>Buy Robo Passes when missing</h3>
            </div>
            <CheckField checked={buyPasses} onChange={onBuyPasses} label={buyPasses ? 'Enabled' : 'Disabled'} />
          </section>

          <section className={`panel option-card${!redQuests ? ' option-span-full' : ''}`} aria-label="Auto Drives">
            <div className="option-head">
              {selectedDriveIcon && (
                <img src={selectedDriveIcon} alt="" className="option-game-icon" draggable={false} />
              )}
              <h3>Auto Drives</h3>
            </div>
            <Dropdown
              value={driveToBuy}
              options={BUY_DRIVE_OPTIONS}
              onChange={(val) => onDriveToBuy(val as BuyDriveKey)}
              ariaLabel="Drive to buy and use"
              variant="preset"
            />
          </section>

          <section className="panel option-card option-span-full" aria-label="Favourite Fields">
            <div className="option-head">
              <img src={fieldDiceIcon} alt="" className="option-game-icon" draggable={false} />
              <h3>Favourite Fields</h3>
            </div>
            <div className="fav-fields-grid">
              <div className="field">
                <label>Red</label>
                <Dropdown
                  value={favFieldRed}
                  options={FIELD_OPTIONS}
                  onChange={onFavFieldRed}
                  ariaLabel="Favourite Red pollen field"
                  variant="field"
                  direction="up"
                />
              </div>
              <div className="field">
                <label>Blue</label>
                <Dropdown
                  value={favFieldBlue}
                  options={FIELD_OPTIONS}
                  onChange={onFavFieldBlue}
                  ariaLabel="Favourite Blue pollen field"
                  variant="field"
                  direction="up"
                />
              </div>
              <div className="field">
                <label>White</label>
                <Dropdown
                  value={favFieldWhite}
                  options={FIELD_OPTIONS}
                  onChange={onFavFieldWhite}
                  ariaLabel="Favourite White pollen field"
                  variant="field"
                  direction="up"
                />
              </div>
            </div>
          </section>
        </div>
      )}

      {subTab === 'quests' && (
        <section className="panel priority-panel" aria-label="Quest priorities">
          <div className="panel-head">
            <h3>Quest Priority <span className="inline-meta">· {preset}</span></h3>
            <button type="button" className="btn btn-ghost" onClick={onResetQuests}>
              <RotateCcw size={12} />
              Reset
            </button>
          </div>
          <div className="priority-toolbar">
            <span className="priority-tag">Drag or edit (0–100)</span>
            <div className="search-box">
              <Search size={13} aria-hidden="true" />
              <input
                type="search"
                aria-label="Search quests"
                placeholder="Search quests…"
                value={questSearch}
                onChange={(e) => setQuestSearch(e.target.value)}
              />
            </div>
          </div>
          <PriorityList
            items={quests.filter((q) => q.name.toLowerCase().includes(questQuery))}
            scores={questPriorities}
            onChange={onQuestPriorities}
            suffix="quest priority"
          >
            {(q) => (
              <>
                <QuestIcon id={q.id} />
                <span className="priority-copy">
                  <span className="priority-title"><strong>{q.name}</strong></span>
                </span>
                <span className="priority-tag">Def {redQuests ? q.red : q.blue}</span>
              </>
            )}
          </PriorityList>
        </section>
      )}

      {subTab === 'bees' && (
        <section className="panel priority-panel" aria-label="Bee priorities">
          <div className="panel-head">
            <h3>Bee Priority</h3>
            <button type="button" className="btn btn-ghost" onClick={onResetBees}>
              <RotateCcw size={12} />
              Reset ({preset.toUpperCase()})
            </button>
          </div>

          <div className="priority-toolbar">
            <div className="chip-group" role="group" aria-label="Filter bees by rarity">
              {BEE_RARITIES.map((r) => (
                <button
                  key={r}
                  type="button"
                  className={`chip${beeRarity === r ? ' is-on' : ''}`}
                  onClick={() => setBeeRarity(r)}
                >
                  {r === 'all' ? 'All' : r[0].toUpperCase() + r.slice(1)}
                </button>
              ))}
            </div>
            <div className="search-box">
              <Search size={13} aria-hidden="true" />
              <input
                type="search"
                aria-label="Search bees"
                placeholder="Search bees…"
                value={beeSearch}
                spellCheck={false}
                onChange={(e) => setBeeSearch(e.target.value)}
              />
            </div>
          </div>

          <PriorityList items={filteredBees} scores={beePriorities} onChange={onBeePriorities}>
            {(bee) => (
              <>
                <span
                  className="bee-icon"
                  style={{ backgroundColor: BEE_RARITY_BG[bee.rarity] }}
                  aria-hidden="true"
                >
                  {BEE_ICONS[bee.id] && <img src={BEE_ICONS[bee.id]} alt="" width={22} height={22} />}
                </span>
                <div className="priority-copy">
                  <div className="priority-title">
                    <strong>{bee.name}</strong>
                    <span className={`rarity-pill rarity-${bee.rarity}`}>{bee.rarity}</span>
                  </div>
                </div>
              </>
            )}
          </PriorityList>
        </section>
      )}

      {subTab === 'upgrades' && (
        <section className="panel priority-panel" aria-label="Upgrade priorities">
          <div className="panel-head">
            <h3>Upgrade Priority</h3>
            <button type="button" className="btn btn-ghost" onClick={onResetUpgrades}>
              <RotateCcw size={12} />
              Defaults
            </button>
          </div>

          <div className="priority-toolbar">
            <div className="chip-group" role="group" aria-label="Filter upgrades by rarity">
              {UPGRADE_RARITIES.map((r) => (
                <button
                  key={r}
                  type="button"
                  className={`chip${upgRarity === r ? ' is-on' : ''}`}
                  onClick={() => setUpgRarity(r)}
                >
                  {r === 'all' ? 'All' : r[0].toUpperCase() + r.slice(1)}
                </button>
              ))}
            </div>
            <div className="search-box">
              <Search size={13} aria-hidden="true" />
              <input
                type="search"
                aria-label="Search upgrades"
                placeholder="Search upgrades…"
                value={upgSearch}
                spellCheck={false}
                onChange={(e) => setUpgSearch(e.target.value)}
              />
            </div>
          </div>

          <PriorityList
            items={filteredUpgrades}
            scores={upgradeScores(upgradeRules)}
            onChange={onUpgradePriorities}
            dimmed={(upg) => !upgradeRules[upg.id].enabled}
            pinned={(upg) => isCogUpgrade(upg.id)}
          >
            {(upg) => (
              <>
                <div className="priority-copy">
                  <div className="priority-title">
                    <strong>{upg.name}</strong>
                    <span className={`rarity-pill rarity-${upg.rarity}`}>{upg.rarity}</span>
                    <span className="cap-pill">Max {upg.cap}</span>
                  </div>
                  <span className="priority-effect">{upg.effect}</span>
                </div>
                <div className="upgrade-row-controls">
                  <CheckField
                    checked={upgradeRules[upg.id].enabled}
                    onChange={(checked) => onUpgradeRule(upg.id, { enabled: checked })}
                    label="On"
                  />
                  <CheckField
                    checked={upgradeRules[upg.id].lockNextRound}
                    onChange={(checked) => onUpgradeRule(upg.id, { lockNextRound: checked })}
                    label="Lock"
                  />
                </div>
              </>
            )}
          </PriorityList>
        </section>
      )}
    </div>
  );
}
