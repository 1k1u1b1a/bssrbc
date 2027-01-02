import NumberFlow, { continuous } from '@number-flow/react';
import { Pause, Play, Square } from 'lucide-react';
import {
  DRIVES,
  PRESET_OPTIONS,
  type DriveCounts,
  type PresetKey,
  type Status,
} from '../data';
import { Dropdown } from './Dropdown';

interface MainTabProps {
  status: Status;
  altSession: boolean;
  paused: boolean;
  stats: DriveCounts;
  preset: PresetKey;
  onPresetChange: (preset: PresetKey) => void;
  hotkeys: { start: string; pause: string; stop: string };
  onStart: () => void;
  onPause: () => void;
  onStop: () => void;
}

const SPIN_TIMING = { duration: 900, easing: 'cubic-bezier(.2,.8,.2,1)' };
const WHOLE_FORMAT = { maximumFractionDigits: 0 };
const PLUGINS = [continuous];

export function MainTab({
  status,
  altSession,
  paused,
  stats,
  preset,
  onPresetChange,
  hotkeys,
  onStart,
  onPause,
  onStop,
}: MainTabProps) {
  const running = status === 'generating';
  const stateName = paused ? 'idle' : status;
  const totalDrives = stats.blue + stats.red + stats.white + stats.glitched;

  const statusTitle =
    status === 'idle' ? 'Ready' : status === 'done' ? 'Complete' : paused ? 'Paused' : 'Running';

  const statusText = altSession
    ? running
      ? 'This alt is controlled by the main session. Stop disconnects it.'
      : 'Waiting for the main session to start gathering.'
    : status === 'idle'
      ? 'Press Start to begin.'
      : status === 'done'
        ? 'Challenge complete. Collected drives are shown below.'
        : paused
          ? 'Paused. Press Resume or your pause hotkey to continue.'
          : 'Challenge in progress. Keep Roblox focused while running.';

  return (
    <div className="tab-page">
      <section className="panel launch-card" aria-label="Launch controls" data-status={status}>
        <div className="launch-top">
          <div className="launch-info">
            <div className="launch-title-row">
              <h3>{statusTitle}</h3>
              <span className={`status-pill status-pill-${stateName}`}>
                <span className={`live-dot status-${stateName}`} aria-hidden="true" />
                {paused ? 'Paused' : status === 'idle' ? 'Waiting' : status === 'done' ? 'Done' : 'Active'}
              </span>
            </div>
            <p className="panel-sub panel-sub-wrap">{statusText}</p>
          </div>

          <div className="launch-preset">
            <span className="section-label">Preset</span>
            <Dropdown
              value={preset}
              options={PRESET_OPTIONS}
              onChange={(value) => onPresetChange(value as PresetKey)}
              ariaLabel="Preset"
              variant="preset"
            />
          </div>
        </div>

        <button
          type="button"
          className={`start-btn${running ? ' is-running' : ''}`}
          onClick={onStart}
          disabled={running || altSession}
        >
          <Play size={16} fill="currentColor" />
          <span>{altSession ? 'Controlled by main' : `Start (${hotkeys.start})`}</span>
        </button>

        <div className="launch-secondary">
          <button
            type="button"
            className="btn btn-ghost"
            onClick={onPause}
            disabled={!running}
          >
            <Pause size={13} />
            {paused ? `Resume (${hotkeys.pause})` : `Pause (${hotkeys.pause})`}
          </button>
          <button
            type="button"
            className="btn btn-ghost btn-ghost-danger"
            onClick={onStop}
            disabled={status === 'idle'}
          >
            <Square size={11} fill="currentColor" />
            Stop ({hotkeys.stop})
          </button>
        </div>
      </section>

      <section className="panel stats-card" aria-label="Statistics">
        <div className="panel-head">
          <h3>Drives used</h3>
          <span className="count-pill">{totalDrives} total</span>
        </div>

        <div className="stats-grid">
          {DRIVES.map((drive) => (
            <div key={drive.key} className="stat-tile" data-drive={drive.key}>
              <span className="stat-img">
                <img src={drive.image} alt="" draggable={false} />
              </span>
              <span className="stat-copy">
                <strong className="stat-number">
                  <NumberFlow
                    value={stats[drive.key]}
                    locales="en-US"
                    format={WHOLE_FORMAT}
                    plugins={PLUGINS}
                    trend={1}
                    spinTiming={SPIN_TIMING}
                  />
                </strong>
                <span>{drive.label}</span>
              </span>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
