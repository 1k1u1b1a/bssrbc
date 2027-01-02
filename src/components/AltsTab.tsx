import { useState } from 'react';
import { Check, Copy, CirclePause, CirclePlay, CircleStop, Unplug, UserCheck, UserRound, X } from 'lucide-react';
import { ALT_FIELD_OPTIONS, GUMDROP_SLOTS, type AltAccount } from '../data';
import { Switch } from './Controls';
import { Dropdown } from './Dropdown';

export interface PendingAlt {
  id: string;
  name: string;
}

export interface LinkState {
  role: 'off' | 'main' | 'alt' | 'connecting' | 'requesting';
  key?: string;
  field?: string;
  idleField?: string;
  activity?: AltAccount['activity'];
  info?: string;
  running?: boolean;
  paused?: boolean;
  mainFound?: boolean;
  pending?: PendingAlt[];
  alts: AltAccount[];
}

interface AltsTabProps {
  link: LinkState;
  ipcName: string;
  account: string;
  syncAltGumdrops: boolean;
  onGumdropsSlot: (id: string, slot: number) => void;
  onIpcName: (name: string) => void;
  onAccount: (name: string) => void;
  onAction: (action: string, id?: string, field?: string) => void;
}

export function AltsTab({ link, ipcName, account, onIpcName, onAccount, onAction, syncAltGumdrops, onGumdropsSlot }: AltsTabProps) {
  const { alts } = link;
  const pending = link.pending ?? [];
  const [copied, setCopied] = useState(false);
  const copyCode = async () => {
    if (!link.key) return;
    try {
      await navigator.clipboard.writeText(link.key);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      const field = document.getElementById('alt-ipc-name') as HTMLInputElement | null;
      field?.focus();
      field?.select();
    }
  };
  const target = ALT_FIELD_OPTIONS.find((option) => option.value === link.field)?.label;
  const linked = link.role !== 'off';
  const joining = !linked && ipcName.trim() !== '';
  const connecting = link.role === 'connecting' || link.role === 'requesting';

  return (
    <div className="tab-page">
      <div className="alts-grid">
        <div className="alts-main">
          <section className="panel" aria-label="Connected alts">
            <div className="panel-head">
              <h3>{link.role === 'alt' ? 'Alt session' : 'Connected alts'}</h3>
              <span className="count-pill">{link.role === 'alt' ? link.activity ?? 'idle' : alts.length + ' online'}</span>
            </div>

            {link.role === 'main' && pending.length > 0 && (
              <div className="alt-pending-list" role="region" aria-label="Pending approval">
                <span className="section-label">Pending approval</span>
                {pending.map((item) => (
                  <div key={item.id} className="alt-row alt-pending-row">
                    <span className="account-avatar" aria-hidden="true">
                      <UserCheck size={14} />
                    </span>
                    <span className="alt-identity">
                      <strong title={item.name}>{item.name}</strong>
                      <span className="alt-transport-tag">Wants to connect</span>
                    </span>
                    <div className="alt-pending-actions">
                      <button
                        type="button"
                        className="btn btn-accent"
                        onClick={() => onAction('approve', item.id)}
                      >
                        <Check size={12} />
                        Approve
                      </button>
                      <button
                        type="button"
                        className="btn btn-ghost btn-ghost-danger"
                        title={`Deny ${item.name}`}
                        onClick={() => onAction('deny', item.id)}
                      >
                        <X size={12} />
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}

            {link.role === 'alt' ? (
              <div className="alt-empty">
                <p>Linked to the main session</p>
                <span>{target ? 'Assigned to ' + target : 'Waiting for a field assignment'}</span>
              </div>
            ) : alts.length === 0 ? (
              <div className="alt-empty">
                <p>No alts connected</p>
                <span>{pending.length > 0 ? 'Approve the request above.' : 'Open RBC Macro in another session to discover.'}</span>
              </div>
            ) : (
              <div className="alt-list">
                {alts.map((alt) => (
                  <div key={alt.id} className="alt-row is-on">
                    <span className="account-avatar" aria-hidden="true">
                      <UserRound size={14} />
                    </span>
                    <span className="alt-identity">
                      <strong title={alt.name}>{alt.name}</strong>
                      <span className="alt-transport-tag" data-activity={alt.activity}>
                        <span className="account-dot" aria-hidden="true" />
                        {alt.transport.toUpperCase()} · {alt.activity ?? 'idle'}
                      </span>
                      {link.running && alt.assigned && (
                        <span className="alt-target">{ALT_FIELD_OPTIONS.find((option) => option.value === alt.assigned)?.label}</span>
                      )}
                    </span>
                    <div className="alt-assignments">
                      <Dropdown
                        value={alt.field}
                        options={ALT_FIELD_OPTIONS}
                        onChange={(value) => onAction('assign', alt.id, value)}
                        ariaLabel={`${alt.name} field`}
                        variant="field"
                      />
                      {syncAltGumdrops && (
                        <Dropdown
                          ariaLabel={`${alt.name} gumdrops slot`}
                          className="gumdrop-slot"
                          value={String(alt.gumdropsSlot ?? 2)}
                          options={GUMDROP_SLOTS}
                          onChange={(value) => onGumdropsSlot(alt.id, Number(value))}
                          variant="small"
                        />
                      )}
                    </div>
                    <button
                      type="button"
                      className="btn btn-ghost btn-ghost-danger"
                      title={`Disconnect ${alt.name}`}
                      onClick={() => onAction('kick', alt.id)}
                    >
                      <Unplug size={12} />
                    </button>
                  </div>
                ))}
              </div>
            )}

            <div className="card-foot">
              <span className="foot-note">Alts follow your main account depending on the RBC quest.</span>
            </div>
          </section>
        </div>

        <div className="side-stack">
          <section className="panel" aria-label="Alt connection">
            <div className="panel-head">
              <h3>Connection</h3>
            </div>

            <div className="alt-connection-fields">
              {!linked && link.mainFound && (
                <div className="discover-banner" role="status">
                  <span>Main session detected on this PC</span>
                  <button type="button" className="btn btn-accent" onClick={() => onAction('discover')}>
                    Request connection
                  </button>
                </div>
              )}
              {(connecting || link.role === 'alt') && !ipcName ? (
                <span className="field-hint" role="status">
                  {link.info || 'Connected automatically. Disconnect to forget this pairing.'}
                </span>
              ) : (
                <div className="field">
                  <label htmlFor="alt-ipc-name">Pairing code</label>
                  <div className="input-with-btn">
                    <input id="alt-ipc-name" className="control control-mono" autoComplete="off"
                      value={link.key ?? ipcName} maxLength={32} readOnly={linked}
                      placeholder="Paste code to join as alt"
                      onFocus={(event) => event.target.select()} spellCheck={false}
                      onChange={(event) => onIpcName(event.target.value)} />
                    {link.key && (
                      <button type="button" className="btn btn-ghost" onClick={copyCode}
                        aria-label={copied ? 'Copied' : 'Copy pairing code'} title={copied ? 'Copied' : 'Copy pairing code'}>
                        {copied ? <Check size={13} /> : <Copy size={13} />}
                      </button>
                    )}
                  </div>
                  <span className="field-hint" role="status">{link.info || (
                    link.role === 'main' ? 'Share with alts. Turning off clears the code.' :
                    connecting ? 'Connecting to main…' :
                    link.role === 'alt' ? 'Connected. Disconnect to forget pairing.' :
                    joining ? 'Connect once to auto-pair on startup.' : 'Paste the main session’s code to join.'
                  )}</span>
                </div>
              )}
              {!linked && (
                <div className="field">
                  <label htmlFor="alt-account">Account label</label>
                  <input id="alt-account" className="control" value={account} maxLength={32}
                    placeholder="Optional display name" onChange={(event) => onAccount(event.target.value)} />
                </div>
              )}
              {joining ? (
                <button type="button" className="btn btn-accent" onClick={() => onAction('connect')}>
                  Connect
                </button>
              ) : connecting || link.role === 'alt' ? (
                <button type="button" className="btn btn-ghost" onClick={() => onAction('disconnect')}>
                  {connecting ? 'Cancel' : 'Disconnect'}
                </button>
              ) : (
                <Switch
                  checked={link.role === 'main'}
                  onChange={(on) => onAction(on ? 'connect' : 'disconnect')}
                  label="Enable Alts"
                  description={linked ? 'Main session' : 'Host a main session.'}
                />
              )}
            </div>
          </section>

          {link.role === 'main' && (
            <section className="panel remote-card" aria-label="Remote alt control">
              <div className="panel-head">
                <h3>Remote control</h3>
              </div>
              <div className="remote-actions">
                <button
                  type="button"
                  className="btn btn-accent"
                  onClick={() => onAction('start')}
                  disabled={!alts.length || !!link.running}
                >
                  <CirclePlay size={13} />
                  Start Alts
                </button>
                <button
                  type="button"
                  className="btn btn-ghost"
                  onClick={() => onAction('pause')}
                  disabled={!alts.length || !link.running}
                >
                  <CirclePause size={13} />
                  {link.paused ? 'Resume Alts' : 'Pause Alts'}
                </button>
                <button
                  type="button"
                  className="btn btn-ghost btn-ghost-danger"
                  onClick={() => onAction('stop')}
                  disabled={!link.running}
                >
                  <CircleStop size={13} />
                  Stop Alts
                </button>
              </div>
            </section>
          )}
        </div>
      </div>
    </div>
  );
}
