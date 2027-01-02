import { useEffect, useState } from 'react';
import {
  ChevronLeft,
  ChevronRight,
  Clock,
  Eye,
  Minus,
  Plus,
  Sprout,
  Trash2,
  X,
} from 'lucide-react';
import {
  EMPTY_PLANTER_TIME,
  FIELD_ZONES,
  formatPlanterTimer,
  NECTAR_DROPDOWN_OPTIONS,
  NECTAR_MAP,
  NECTAR_PRESET_OPTIONS,
  NECTAR_PRESETS,
  PLANTER_FIELD_MAP,
  PLANTER_FIELDS,
  PLANTER_MAP,
  PLANTERS,
  type HarvestMode,
  type NectarKey,
  type NectarPreset,
  type PlanterFieldKey,
  type PlanterKey,
  type PlantersState,
} from '../plantersData';
import { Dropdown } from './Dropdown';

type SubTab = 'timers' | 'config';

interface PlantersTabProps {
  state: PlantersState;
  running: boolean;
  onChange: (updater: (prev: PlantersState) => PlantersState) => void;
  onAction: (payload: Record<string, unknown>) => void;
  onReadNectars: () => void;
}

export function PlantersTab({
  state,
  running,
  onChange,
  onAction,
  onReadNectars,
}: PlantersTabProps) {
  const [subTab, setSubTab] = useState<SubTab>('config');
  const [nowSec, setNowSec] = useState(() => Math.floor(Date.now() / 1000));
  const [addingSlot, setAddingSlot] = useState<number | null>(null);
  const [addPlanter, setAddPlanter] = useState<PlanterKey>('blue-clay');
  const [addField, setAddField] = useState<PlanterFieldKey>('pine-tree');
  const [addHours, setAddHours] = useState('2');
  const [addMins, setAddMins] = useState('0');
  const [addSecs, setAddSecs] = useState('0');

  useEffect(() => {
    const timer = window.setInterval(() => setNowSec(Math.floor(Date.now() / 1000)), 1000);
    return () => window.clearInterval(timer);
  }, []);

  const applyPreset = (preset: NectarPreset) => {
    if (preset === 'custom') {
      onChange((prev) => ({ ...prev, nectar_preset: 'custom' }));
      return;
    }
    const def = NECTAR_PRESETS[preset];
    onChange((prev) => ({
      ...prev,
      nectar_preset: preset,
      nectar_priorities: def.priorities.map((p) => ({ ...p })),
      allowed_fields: [...def.fields],
    }));
  };

  const setPriorityNectar = (index: number, raw: string) => {
    onChange((prev) => {
      const next = prev.nectar_priorities.map((p) => ({ ...p }));
      next[index].nectar = (raw || null) as NectarKey | null;
      const seen = new Set<NectarKey>();
      let closed = false;
      for (let i = 0; i < 5; i++) {
        if (closed || !next[i].nectar || seen.has(next[i].nectar!)) {
          next[i].nectar = null;
          closed = true;
        } else {
          seen.add(next[i].nectar!);
        }
      }
      return { ...prev, nectar_preset: 'custom', nectar_priorities: next };
    });
  };

  const setPriorityMin = (index: number, delta: number) => {
    onChange((prev) => {
      const next = prev.nectar_priorities.map((p) => ({ ...p }));
      next[index].min_percent = Math.min(90, Math.max(10, next[index].min_percent + delta));
      return { ...prev, nectar_preset: 'custom', nectar_priorities: next };
    });
  };

  const toggleAllowedPlanter = (key: PlanterKey) => {
    onChange((prev) => ({
      ...prev,
      allowed_planters: prev.allowed_planters.includes(key)
        ? prev.allowed_planters.filter((p) => p !== key)
        : [...prev.allowed_planters, key],
    }));
  };

  const toggleAllowedField = (key: PlanterFieldKey) => {
    onChange((prev) => ({
      ...prev,
      nectar_preset: 'custom',
      allowed_fields: prev.allowed_fields.includes(key)
        ? prev.allowed_fields.filter((f) => f !== key)
        : [...prev.allowed_fields, key],
    }));
  };

  const confirmAddSlot = () => {
    if (addingSlot === null) return;
    onAction({
      action: 'addSlot',
      slot: addingSlot,
      planter: addPlanter,
      field: addField,
      hours: Number(addHours) || 0,
      mins: Number(addMins) || 0,
      secs: Number(addSecs) || 0,
    });
    setAddingSlot(null);
  };

  const activeCount = state.slots.filter((s) => s.name && s.field).length;

  return (
    <div className="tab-page">
      <div className="subbar planters-topbar">
        <div className="segmented" role="group" aria-label="Planters enabled">
          <button
            type="button"
            className={`segment${!state.enabled ? ' is-active' : ''}`}
            onClick={() => onChange((prev) => ({ ...prev, enabled: false }))}
          >
            Off
          </button>
          <button
            type="button"
            className={`segment${state.enabled ? ' is-active' : ''}`}
            onClick={() => onChange((prev) => ({ ...prev, enabled: true }))}
          >
            On
          </button>
        </div>

        <div className="planters-actions">
          <button
            type="button"
            className="btn btn-ghost"
            disabled={running}
            onClick={onReadNectars}
          >
            <Eye size={13} />
            Read Nectars
          </button>
        </div>
      </div>

      <div className="subbar">
        <div className="segmented segmented-wide" role="tablist" aria-label="Planter sections">
          <button
            type="button"
            role="tab"
            aria-selected={subTab === 'config'}
            className={`segment${subTab === 'config' ? ' is-active' : ''}`}
            onClick={() => setSubTab('config')}
          >
            <Sprout size={13} />
            Planters+
            <span className="segment-count">{state.allowed_planters.length}/10</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={subTab === 'timers'}
            className={`segment${subTab === 'timers' ? ' is-active' : ''}`}
            onClick={() => setSubTab('timers')}
          >
            <Clock size={13} />
            Timers
            <span className="segment-count">{activeCount}/3</span>
          </button>
        </div>
      </div>

      {subTab === 'timers' && (
        <div className="planters-stack">
          <div className="planter-slots-grid">
            {state.slots.map((slot, i) => {
              const empty = !slot.name || !slot.field;
              const pDef = slot.name ? PLANTER_MAP[slot.name] : null;
              const fDef = slot.field ? PLANTER_FIELD_MAP[slot.field] : null;
              const nDef = slot.nectar ? NECTAR_MAP[slot.nectar] : null;
              const remaining = slot.harvest_time >= EMPTY_PLANTER_TIME
                ? EMPTY_PLANTER_TIME
                : slot.harvest_time - nowSec;
              const label = empty ? 'Empty' : formatPlanterTimer(remaining);
              const isReady = !empty && remaining <= 0;

              return (
                <section
                  key={i}
                  className={`panel planter-slot-card${isReady ? ' is-ready' : ''}${empty ? ' is-empty' : ''}`}
                  style={nDef ? { '--nectar-color': nDef.color } as React.CSSProperties : undefined}
                >
                  <div className="planter-slot-head">
                    <span className="section-label">Slot {i + 1}</span>
                    <span className={`planter-timer-badge${isReady ? ' is-ready' : ''}`}>
                      {label}
                    </span>
                  </div>

                  <div className="planter-slot-icons">
                    {empty ? (
                      <div className="planter-slot-placeholder">No active planter</div>
                    ) : (
                      <>
                        {fDef && (
                          <span className="planter-big-icon" title={fDef.label}>
                            <img src={fDef.image} alt={fDef.label} draggable={false} />
                          </span>
                        )}
                        {pDef && (
                          <span className="planter-big-icon" title={pDef.label}>
                            <img src={pDef.image} alt={pDef.label} draggable={false} />
                          </span>
                        )}
                        {nDef && (
                          <span className="planter-nectar-pip" title={nDef.label}>
                            <img src={nDef.image} alt={nDef.label} draggable={false} />
                          </span>
                        )}
                      </>
                    )}
                  </div>

                  {!empty && fDef && pDef && (
                    <div className="planter-slot-meta">
                      <strong>{pDef.shortLabel}</strong>
                      <span>
                        {fDef.label}
                        {slot.est_percent > 0 ? ` · +${Math.round(slot.est_percent)}%` : ''}
                      </span>
                    </div>
                  )}

                  <div className="planter-slot-btns">
                    <button
                      type="button"
                      className="btn btn-ghost"
                      disabled={empty}
                      onClick={() => onAction({ action: 'ready', slot: i })}
                    >
                      Ready
                    </button>
                    {empty ? (
                      <button
                        type="button"
                        className="btn btn-accent"
                        onClick={() => setAddingSlot(addingSlot === i ? null : i)}
                      >
                        <Plus size={12} />
                        Add
                      </button>
                    ) : (
                      <button
                        type="button"
                        className="btn btn-ghost btn-ghost-danger"
                        onClick={() => onAction({ action: 'clear', slot: i })}
                      >
                        <Trash2 size={11} />
                        Clear
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn btn-ghost"
                      disabled={empty}
                      onClick={() => onAction({ action: 'adjustHour', slot: i, delta: -1 })}
                    >
                      -1h
                    </button>
                    <button
                      type="button"
                      className="btn btn-ghost"
                      disabled={empty}
                      onClick={() => onAction({ action: 'adjustHour', slot: i, delta: 1 })}
                    >
                      +1h
                    </button>
                  </div>
                </section>
              );
            })}
          </div>

          {addingSlot !== null && (
            <section className="panel planter-add-panel" aria-label={`Add planter to slot ${addingSlot + 1}`}>
              <div className="panel-head">
                <h3>Add to Slot {addingSlot + 1}</h3>
                <button type="button" className="btn btn-ghost" onClick={() => setAddingSlot(null)}>
                  <X size={12} />
                  Cancel
                </button>
              </div>
              <div className="planter-add-pickers">
                <div className="field">
                  <label>Planter</label>
                  <div className="planter-mini-grid">
                    {PLANTERS.map((p) => (
                      <button
                        key={p.key}
                        type="button"
                        className={`icon-tile${addPlanter === p.key ? ' is-on' : ''}`}
                        title={p.label}
                        onClick={() => setAddPlanter(p.key)}
                      >
                        <img src={p.image} alt={p.shortLabel} draggable={false} />
                        <span>{p.shortLabel}</span>
                      </button>
                    ))}
                  </div>
                </div>
                <div className="field">
                  <label>Field</label>
                  <div className="planter-mini-grid">
                    {PLANTER_FIELDS.map((f) => {
                      const n = NECTAR_MAP[f.nectar];
                      return (
                        <button
                          key={f.key}
                          type="button"
                          className={`icon-tile${addField === f.key ? ' is-on' : ''}`}
                          title={`${f.label} (${n.label})`}
                          onClick={() => setAddField(f.key)}
                        >
                          <img className="tile-nectar-pip" src={n.image} alt={n.label} draggable={false} />
                          <img src={f.image} alt={f.label} draggable={false} />
                          <span>{f.label}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              </div>
              <div className="planter-add-footer">
                <div className="field-row planter-hms">
                  <label className="hms-field">
                    <span>H</span>
                    <input className="control control-mono" type="number" min={0} max={23} value={addHours} onChange={(e) => setAddHours(e.target.value)} />
                  </label>
                  <label className="hms-field">
                    <span>M</span>
                    <input className="control control-mono" type="number" min={0} max={59} value={addMins} onChange={(e) => setAddMins(e.target.value)} />
                  </label>
                  <label className="hms-field">
                    <span>S</span>
                    <input className="control control-mono" type="number" min={0} max={59} value={addSecs} onChange={(e) => setAddSecs(e.target.value)} />
                  </label>
                </div>
                <button type="button" className="btn btn-accent" onClick={confirmAddSlot}>
                  Save Slot {addingSlot + 1}
                </button>
              </div>
            </section>
          )}
        </div>
      )}

      {subTab === 'config' && (
        <div className="planters-stack">
          <div className="planters-auto-top">
            <section className="panel" aria-label="Nectar priorities">
              <div className="panel-head">
                <h3>Nectar Priority</h3>
                <div className="planter-inline-preset">
                  <Dropdown
                    value={state.nectar_preset}
                    options={NECTAR_PRESET_OPTIONS}
                    onChange={(v) => applyPreset(v as NectarPreset)}
                    ariaLabel="Nectar preset"
                    variant="small"
                  />
                </div>
              </div>
              <div className="nectar-prio-list">
                {state.nectar_priorities.map((entry, idx) => {
                  const prevDisabled = idx > 0 && !state.nectar_priorities[idx - 1].nectar;
                  const usedByPrev = new Set(
                    state.nectar_priorities.slice(0, idx).map((p) => p.nectar).filter(Boolean),
                  );
                  const opts = NECTAR_DROPDOWN_OPTIONS.filter(
                    (o) => o.value === '' || !usedByPrev.has(o.value as NectarKey),
                  );
                  return (
                    <div key={idx} className="nectar-prio-row">
                      <span className="nectar-rank">{idx + 1}</span>
                      <Dropdown
                        value={entry.nectar ?? ''}
                        options={opts}
                        disabled={prevDisabled}
                        onChange={(v) => setPriorityNectar(idx, v)}
                        ariaLabel={`Nectar priority ${idx + 1}`}
                        variant="field"
                        className="nectar-prio-dd"
                      />
                      <div className="control slot-stepper nectar-min-step" role="group" aria-label={`Minimum percent for priority ${idx + 1}`}>
                        <button
                          type="button"
                          disabled={prevDisabled || !entry.nectar || entry.min_percent <= 10}
                          onClick={() => setPriorityMin(idx, -10)}
                        >
                          <Minus size={11} />
                        </button>
                        <output>{entry.min_percent}%</output>
                        <button
                          type="button"
                          disabled={prevDisabled || !entry.nectar || entry.min_percent >= 90}
                          onClick={() => setPriorityMin(idx, 10)}
                        >
                          <Plus size={11} />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </section>

            <section className="panel" aria-label="Harvest rules">
              <div className="panel-head">
                <h3>Harvest &amp; Limits</h3>
              </div>
              <div className="form-stack">
                <div className="field">
                  <label>Harvest Every</label>
                  <div className="segmented" role="group" aria-label="Harvest mode">
                    {([
                      ['timed', 'Timed'],
                      ['auto', 'Auto'],
                      ['full', 'Full Grown'],
                    ] as [HarvestMode, string][]).map(([k, lbl]) => (
                      <button
                        key={k}
                        type="button"
                        className={`segment${state.harvest_mode === k ? ' is-active' : ''}`}
                        onClick={() => onChange((p) => ({ ...p, harvest_mode: k }))}
                      >
                        {lbl}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="field-row">
                  <div className="field">
                    <label htmlFor="planter-hours">Hours</label>
                    <input
                      id="planter-hours"
                      className="control control-mono"
                      type="number"
                      min={0.5}
                      max={99}
                      step={0.5}
                      disabled={state.harvest_mode !== 'timed'}
                      value={state.harvest_interval_hours}
                      onChange={(e) => {
                        const n = Number(e.target.value);
                        if (Number.isFinite(n)) {
                          onChange((prev) => ({ ...prev, harvest_interval_hours: Math.max(0.5, Math.min(99, n)) }));
                        }
                      }}
                    />
                  </div>
                  <div className="field">
                    <label>Max Planters</label>
                    <div className="control slot-stepper" role="group" aria-label="Max allowed planters">
                      <button
                        type="button"
                        disabled={state.max_allowed_planters <= 1}
                        onClick={() => onChange((p) => ({ ...p, max_allowed_planters: Math.max(1, p.max_allowed_planters - 1) }))}
                      >
                        <ChevronLeft size={13} />
                      </button>
                      <output>{state.max_allowed_planters}</output>
                      <button
                        type="button"
                        disabled={state.max_allowed_planters >= 3}
                        onClick={() => onChange((p) => ({ ...p, max_allowed_planters: Math.min(3, p.max_allowed_planters + 1) }))}
                      >
                        <ChevronRight size={13} />
                      </button>
                    </div>
                  </div>
                </div>
              </div>
            </section>
          </div>

          <section className="panel" aria-label="Allowed planters">
            <div className="panel-head">
              <h3>Allowed Planters</h3>
              <div className="planters-actions">
                <button
                  type="button"
                  className="btn btn-ghost"
                  onClick={() => onChange((p) => ({ ...p, allowed_planters: PLANTERS.map((x) => x.key) }))}
                >
                  All
                </button>
                <button
                  type="button"
                  className="btn btn-ghost"
                  onClick={() => onChange((p) => ({ ...p, allowed_planters: [] }))}
                >
                  None
                </button>
              </div>
            </div>
            <div className="planter-icon-grid">
              {PLANTERS.map((p) => {
                const on = state.allowed_planters.includes(p.key);
                return (
                  <button
                    key={p.key}
                    type="button"
                    aria-pressed={on}
                    className={`icon-tile${on ? ' is-on' : ''}`}
                    onClick={() => toggleAllowedPlanter(p.key)}
                  >
                    <img src={p.image} alt="" draggable={false} />
                    <span>{p.shortLabel}</span>
                  </button>
                );
              })}
            </div>
          </section>

          <section className="panel" aria-label="Allowed fields">
            <div className="panel-head">
              <h3>Allowed Fields</h3>
              <span className="count-pill">{state.allowed_fields.length}/17 enabled</span>
            </div>
            <div className="field-zones-stack">
              {FIELD_ZONES.map((zone) => {
                const zoneFields = PLANTER_FIELDS.filter((f) => f.zone === zone);
                return (
                  <div key={zone} className="field-zone-group">
                    <span className="section-label">{zone}</span>
                    <div className="planter-field-grid">
                      {zoneFields.map((f) => {
                        const on = state.allowed_fields.includes(f.key);
                        const n = NECTAR_MAP[f.nectar];
                        return (
                          <button
                            key={f.key}
                            type="button"
                            aria-pressed={on}
                            className={`field-tile${on ? ' is-on' : ''}`}
                            title={`${f.label} — ${n.label}`}
                            onClick={() => toggleAllowedField(f.key)}
                          >
                            <img src={f.image} alt="" draggable={false} />
                            <span className="field-tile-copy">
                              <strong>{f.label}</strong>
                            </span>
                            <img className="field-nectar-icon" src={n.image} alt={n.label} draggable={false} />
                          </button>
                        );
                      })}
                    </div>
                  </div>
                );
              })}
            </div>
          </section>
        </div>
      )}
    </div>
  );
}
