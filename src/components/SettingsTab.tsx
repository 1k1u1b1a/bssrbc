import { useState, type KeyboardEvent } from 'react';
import { ChevronLeft, ChevronRight, Cpu, Disc3, Keyboard, Link2, ScanText, Target } from 'lucide-react';
import {
  BUY_DRIVE_OPTIONS,
  type BuyDriveKey,
  LAUNCH_MODES,
  PRESET_OPTIONS,
  roundLimit,
  type DropdownOption,
  type PresetKey,
} from '../data';
import { CheckField } from './Controls';
import { Dropdown } from './Dropdown';

export interface Hotkeys {
  start: string;
  pause: string;
  stop: string;
}

export interface OcrDiagnosticResult {
  target: string;
  ok: boolean;
  summary: string;
  rawText: string;
  time: string;
}

export type OcrTestTarget = 'top_prompt' | 'quests' | 'bees' | 'quest_complete' | 'ai_model' | 'aerial_model' | 'target_overlay' | 'target_chase' | 'smiley_stand' | 'haste_overlay' | 'sprinkler_pixel';

export type DriveTestAction = 'cogs' | 'inventory' | 'shop' | 'popup' | 'craftOne';
export interface DriveTestStatus {
  action: DriveTestAction;
  message: string;
  ok?: boolean;
}

interface DriveTestProps {
  drive: BuyDriveKey;
  onDrive: (value: BuyDriveKey) => void;
  driveTest: DriveTestStatus | null;
  onDriveTest: (action: DriveTestAction) => void;
  running: boolean;
}

interface SettingsTabProps extends DriveTestProps {
  preset: PresetKey;
  onPresetChange: (preset: PresetKey) => void;
  ground: boolean;
  aerial: boolean;
  roundAim: string;
  onRoundAim: (value: string) => void;
  hiveSlot: string;
  onHiveSlot: (value: string) => void;
  privateServer: string;
  onPrivateServer: (value: string) => void;
  launchMode: string;
  onLaunchMode: (value: string) => void;
  moveSpeed: string;
  onMoveSpeed: (value: string) => void;
  hastyBeeIncluded: boolean;
  onHastyBeeIncluded: (value: boolean) => void;
  waitBetweenRounds: string;
  onWaitBetweenRounds: (value: string) => void;
  hotkeys: Hotkeys;
  onHotkey: (key: keyof Hotkeys, value: string) => void;
  ocrResult: OcrDiagnosticResult | null;
  onTestOcr: (target: OcrTestTarget) => void;
}

const LAUNCH_OPTIONS: DropdownOption[] = LAUNCH_MODES;

function keyLabel(key: string): string {
  return key.length === 1 ? key.toUpperCase() : key;
}

export function SettingsTab({
  preset,
  onPresetChange,
  ground,
  aerial,
  roundAim,
  onRoundAim,
  hiveSlot,
  onHiveSlot,
  privateServer,
  onPrivateServer,
  launchMode,
  onLaunchMode,
  moveSpeed,
  onMoveSpeed,
  hastyBeeIncluded,
  onHastyBeeIncluded,
  waitBetweenRounds,
  onWaitBetweenRounds,
  hotkeys,
  onHotkey,
  ocrResult,
  onTestOcr,
  ...driveProps
}: SettingsTabProps) {
  const cap = roundLimit(preset, ground);
  const onHotkeyKeyDown = (
    event: KeyboardEvent<HTMLInputElement>,
    key: keyof Hotkeys,
  ) => {
    if (event.key === 'Tab' || event.key === 'Shift' || event.key === 'Control' || event.key === 'Alt' || event.key === 'Meta') {
      return;
    }
    event.preventDefault();
    onHotkey(key, event.key === ' ' ? 'Space' : event.key);
  };

  const hotkeyFields: { key: keyof Hotkeys; label: string; hint: string }[] = [
    { key: 'start', label: 'Start Macro', hint: 'Default F1' },
    { key: 'pause', label: 'Pause Macro', hint: 'Default F2' },
    { key: 'stop', label: 'Stop Macro', hint: 'Default F3' },
  ];

  return (
    <div className="tab-page">
      <div className="settings-grid">
        <div className="side-stack">
        <section className="panel" aria-label="Macro settings">
          <div className="panel-head">
            <h3>Setup</h3>
            <Target size={14} className="panel-head-icon" aria-hidden="true" />
          </div>

          <div className="form-stack">
            <div className="field">
              <label>Preset</label>
              <Dropdown
                value={preset}
                options={PRESET_OPTIONS}
                onChange={(value) => onPresetChange(value as PresetKey)}
                ariaLabel="Preset"
                variant="preset"
              />
            </div>

            <div className="field-row">
              <div className="field">
                <label htmlFor="set-round-aim">Round aim (1–{cap})</label>
                <input
                  id="set-round-aim"
                  className="control control-mono"
                  type="text"
                  inputMode="numeric"
                  value={roundAim}
                  placeholder={String(cap)}
                  onFocus={(event) => event.target.select()}
                  onBlur={() => { if (!roundAim) onRoundAim(String(cap)); }}
                  onChange={(event) => {
                    const next = event.target.value.replace(/\D/g, '').slice(0, 2);
                    onRoundAim(next ? String(Math.min(cap, Math.max(1, Number(next)))) : '');
                  }}
                />
              </div>
              <div className="field">
                <label>Hive slot</label>
                <div className="control slot-stepper" role="group" aria-label="Hive slot">
                  <button type="button" aria-label="Previous hive slot" disabled={Number(hiveSlot) <= 1}
                    onClick={() => onHiveSlot(String(Number(hiveSlot) - 1))}><ChevronLeft size={14} /></button>
                  <output aria-live="polite">{hiveSlot}</output>
                  <button type="button" aria-label="Next hive slot" disabled={Number(hiveSlot) >= 6}
                    onClick={() => onHiveSlot(String(Number(hiveSlot) + 1))}><ChevronRight size={14} /></button>
                </div>
              </div>
            </div>

            <div className="field-row">
              <div className="field">
                <div className="field-label-row">
                  <label htmlFor="set-movespeed">Speed</label>
                  <CheckField
                    checked={hastyBeeIncluded}
                    onChange={onHastyBeeIncluded}
                    label="Hasty"
                  />
                </div>
                <input
                  id="set-movespeed"
                  className="control control-mono"
                  type="text"
                  inputMode="decimal"
                  value={moveSpeed}
                  placeholder="29"
                  onChange={(event) => {
                    const next = event.target.value.replace(',', '.');
                    if (!/^\d{0,3}(\.\d{0,2})?$/.test(next)) return;
                    if (next !== '' && Number(next) > 100) return;
                    onMoveSpeed(next);
                  }}
                  onBlur={() => {
                    if (moveSpeed === '') onMoveSpeed('29');
                    else if (!moveSpeed.includes('.')) onMoveSpeed(`${moveSpeed}.00`);
                    else {
                      const [whole, frac] = moveSpeed.split('.');
                      if (frac.length < 2) onMoveSpeed(`${whole}.${frac.padEnd(2, '0')}`);
                    }
                  }}
                />
                <span className="field-hint">
                  {hastyBeeIncluded
                    ? `No Hasty: ${(Math.max(1, Number(moveSpeed) || 29) / 1.15).toFixed(2)}`
                    : 'Base walkspeed. Default 29.'}
                </span>
              </div>
              <div className="field">
                <label>Launch</label>
                <Dropdown
                  value={launchMode}
                  options={LAUNCH_OPTIONS}
                  onChange={onLaunchMode}
                  ariaLabel="Launch mode"
                />
              </div>
            </div>

            <div className="field">
              <label htmlFor="set-wait-between-rounds">Wait Between Rounds (0–60s)</label>
              <input
                id="set-wait-between-rounds"
                className="control control-mono"
                type="text"
                inputMode="numeric"
                value={waitBetweenRounds}
                placeholder="10"
                onFocus={(event) => event.target.select()}
                onBlur={() => { if (waitBetweenRounds === '') onWaitBetweenRounds('10'); }}
                onChange={(event) => {
                  const next = event.target.value.replace(/\D/g, '').slice(0, 2);
                  onWaitBetweenRounds(next ? String(Math.min(60, Number(next))) : '');
                }}
              />
              <span className="field-hint">
                Seconds at hive after reset. Skipped on Rose → Robo. Default 10.
              </span>
            </div>

            <div className="field">
              <label htmlFor="set-private-server">Private server link</label>
              <div className="affix-input affix-input-icon">
                <Link2 size={13} aria-hidden="true" />
                <input
                  id="set-private-server"
                  className="control control-mono"
                  type="url"
                  value={privateServer}
                  spellCheck={false}
                  placeholder="https://www.roblox.com/games/…"
                  onChange={(event) => onPrivateServer(event.target.value)}
                />
              </div>
            </div>
          </div>
        </section>
        {import.meta.env.DEV && <DriveTests {...driveProps} />}
        </div>

        <div className="side-stack">
          <section className="panel" aria-label="Hotkeys">
            <div className="panel-head">
              <h3>Hotkeys</h3>
              <Keyboard size={14} className="panel-head-icon" aria-hidden="true" />
            </div>

            <div className="hotkey-list">
              {hotkeyFields.map((field) => (
                <label key={field.key} className="hotkey-row">
                  <span className="hotkey-copy">
                    <span className="hotkey-label">{field.label}</span>
                    <span className="hotkey-hint">{field.hint}</span>
                  </span>
                  <input
                    className="hotkey-input"
                    type="text"
                    readOnly
                    aria-label={field.label}
                    value={keyLabel(hotkeys[field.key])}
                    onKeyDown={(event) => onHotkeyKeyDown(event, field.key)}
                  />
                </label>
              ))}
            </div>
          </section>

          <section className="panel" aria-label="Detection status">
            <div className="panel-head">
              <h3>Detection</h3>
              <Cpu size={14} className="panel-head-icon" aria-hidden="true" />
            </div>
            <p className="panel-sub">Target and sprinkler detection are built in.</p>
            <p className="panel-sub">
              {ground ? 'Cogmower detection and round 10 are available.' : 'Cogmower detection and round 10 require a compatible model/best.onnx. Restart after adding it.'}
            </p>
            {ground && !aerial && <p className="panel-sub">Round 10 detection is off. The macro checks fields on foot.</p>}
          </section>

          <section className="panel" aria-label="OCR diagnostics">
            <div className="panel-head">
              <h3>OCR &amp; Vision</h3>
              <ScanText size={14} className="panel-head-icon" aria-hidden="true" />
            </div>

            <div className="ocr-test-grid">
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => onTestOcr('top_prompt')}
              >
                Top Prompt (E)
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => onTestOcr('quests')}
              >
                Quest Cards
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => onTestOcr('bees')}
              >
                Bee Picker
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => onTestOcr('quest_complete')}
              >
                Quest Complete
              </button>
              <button
                type="button"
                className="btn btn-accent"
                disabled={!ground}
                onClick={() => onTestOcr('ai_model')}
              >
                Cogmower Overlay
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                disabled={!aerial}
                onClick={() => onTestOcr('aerial_model')}
              >
                Round 10 detection
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => onTestOcr('target_overlay')}
              >
                Target Overlay
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => onTestOcr('target_chase')}
              >
                Target Chase
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                disabled={!ground}
                onClick={() => onTestOcr('smiley_stand')}
              >
                Smiley (2.15s)
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => onTestOcr('haste_overlay')}
              >
                Haste Overlay
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => onTestOcr('sprinkler_pixel')}
              >
                Sprinkler Align
              </button>
            </div>

            {ocrResult && (
              <div className={`ocr-readout${ocrResult.ok ? ' is-ok' : ''}`}>
                <div className="ocr-readout-head">
                  <strong>{ocrResult.target}</strong>
                  <span>{ocrResult.time}</span>
                </div>
                <p className="ocr-readout-summary">{ocrResult.summary}</p>
                {ocrResult.rawText.trim() && (
                  <pre className="ocr-readout-raw">{ocrResult.rawText.trim()}</pre>
                )}
              </div>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}

export const DRIVE_TEST_LABELS: Record<DriveTestAction, string> = {
  cogs: 'Read Cogs',
  inventory: 'Find drive',
  shop: 'Check shop',
  popup: 'Test use prompt',
  craftOne: 'Craft one',
};

function DriveTests({ drive, onDrive, driveTest, onDriveTest, running }: DriveTestProps) {
  const [confirm, setConfirm] = useState<BuyDriveKey | null>(null);
  const pending = driveTest?.ok === undefined && driveTest !== null;
  const disabled = running || pending;
  const label = BUY_DRIVE_OPTIONS.find((option) => option.value === drive)?.label;
  const test = (action: DriveTestAction) => {
    setConfirm(null);
    onDriveTest(action);
  };

  return (
    <section className="panel drive-tests" aria-label="Auto Drives tests">
      <div className="panel-head">
        <h3>Drive tests</h3>
        <Disc3 size={14} className="panel-head-icon" aria-hidden="true" />
      </div>
      <p className="panel-sub panel-sub-wrap">
        {running ? 'Stop the macro to test drives.' : 'Open Drive Shop for shop checks. Syncs with RBC.'}
      </p>
      <Dropdown
        value={drive}
        options={BUY_DRIVE_OPTIONS}
        ariaLabel="Drive to test"
        variant="preset"
        disabled={disabled}
        onChange={(value) => { setConfirm(null); onDrive(value as BuyDriveKey); }}
      />
      <div className="ocr-test-grid">
        {(['cogs', 'inventory', 'shop', 'popup'] as const).map((action) => (
          <button type="button" className="btn btn-ghost" key={action} disabled={disabled}
            onClick={() => test(action)}>
            {DRIVE_TEST_LABELS[action]}
          </button>
        ))}
      </div>
      <p className="foot-note">These checks spend nothing. The use prompt waits for your choice in Roblox.</p>
      {confirm === drive && !disabled ? (
        <div className="ocr-readout" role="group" aria-label="Confirm one craft">
          <strong>Craft 1 {label}?</strong>
          <p className="ocr-readout-summary">This spends 50 Cogs and the Honey price shown in Roblox. The test clicks Craft Item once.</p>
          <div className="ocr-test-grid">
            <button type="button" className="btn btn-ghost" onClick={() => setConfirm(null)}>Cancel</button>
            <button type="button" className="btn btn-accent" onClick={() => test('craftOne')}>Confirm craft</button>
          </div>
        </div>
      ) : (
        <button type="button" className="btn btn-ghost craft-test" disabled={disabled}
          onClick={() => setConfirm(drive)}>
          Craft 1 {label} for 50 Cogs + Honey
        </button>
      )}
      {driveTest && (
        <div className={`ocr-readout${driveTest.ok ? ' is-ok' : ''}`} role="status" aria-live="polite">
          <div className="ocr-readout-head">
            <strong>{DRIVE_TEST_LABELS[driveTest.action]}</strong>
            <span>{pending ? 'Running' : driveTest.ok ? 'Done' : 'Check failed'}</span>
          </div>
          <p className="ocr-readout-summary">{driveTest.message}</p>
        </div>
      )}
    </section>
  );
}
