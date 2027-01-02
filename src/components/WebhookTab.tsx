import { useState } from 'react';
import { Bell, BellOff, Bot, Eye, EyeOff, Layers, Link2, List, Send, Sparkles, Webhook } from 'lucide-react';
import {
  WEBHOOK_EVENTS,
  WEBHOOK_GROUPS,
  WEBHOOK_PRESETS,
  type WebhookDisplayMode,
  type WebhookEventKey,
  type WebhookMode,
  type WebhookPresetKey,
} from '../data';
import { CheckField } from './Controls';

interface WebhookTabProps {
  mode: WebhookMode;
  onMode: (mode: WebhookMode) => void;
  displayMode: WebhookDisplayMode;
  onDisplayMode: (mode: WebhookDisplayMode) => void;
  accountLabel: string;
  onAccountLabel: (value: string) => void;
  webhookUrl: string;
  onWebhookUrl: (value: string) => void;
  botToken: string;
  onBotToken: (value: string) => void;
  channelId: string;
  onChannelId: (value: string) => void;
  userId: string;
  onUserId: (value: string) => void;
  events: Record<WebhookEventKey, boolean>;
  onEvent: (key: WebhookEventKey, value: boolean) => void;
  pings: Record<WebhookEventKey, boolean>;
  onPing: (key: WebhookEventKey, value: boolean) => void;
  onPreset: (preset: WebhookPresetKey) => void;
  enabled: boolean;
  onEnabled: (value: boolean) => void;
  test: { kind: 'test' | 'preview'; ok?: boolean; message: string } | null;
  onTest: () => void;
  onPreviewAll: () => void;
}

const PRESET_KEYS: WebhookPresetKey[] = ['minimal', 'standard', 'full'];

export function WebhookTab({
  mode,
  onMode,
  displayMode,
  onDisplayMode,
  accountLabel,
  onAccountLabel,
  webhookUrl,
  onWebhookUrl,
  botToken,
  onBotToken,
  channelId,
  onChannelId,
  userId,
  onUserId,
  events,
  onEvent,
  pings,
  onPing,
  onPreset,
  enabled,
  onEnabled,
  test,
  onTest,
  onPreviewAll,
}: WebhookTabProps) {
  const [showToken, setShowToken] = useState(false);
  const active = (key: WebhookEventKey) => events[key] && (key !== 'rewardScreenshot' || events.runSummary);
  const selectedCount = WEBHOOK_EVENTS.filter((event) => active(event.key)).length;
  const busy = test !== null && test.ok === undefined;

  return (
    <div className="tab-page">
      <div className="subbar webhook-subbar">
        <div className="webhook-subbar-left">
          <div className="segmented" role="tablist" aria-label="Webhook mode">
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'webhook'}
              className={`segment${mode === 'webhook' ? ' is-active' : ''}`}
              onClick={() => onMode('webhook')}
            >
              <Webhook size={13} />
              Webhook
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'discord-bot'}
              className={`segment${mode === 'discord-bot' ? ' is-active' : ''}`}
              onClick={() => onMode('discord-bot')}
            >
              <Bot size={13} />
              Discord Bot
            </button>
          </div>

          <div className="segmented" role="tablist" aria-label="Discord log layout">
            <button
              type="button"
              role="tab"
              aria-selected={displayMode === 'live'}
              className={`segment${displayMode === 'live' ? ' is-active' : ''}`}
              title="Edits one status card in place during each run, plus milestone embeds"
              onClick={() => onDisplayMode('live')}
            >
              <Layers size={13} />
              Live Card
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={displayMode === 'feed'}
              className={`segment${displayMode === 'feed' ? ' is-active' : ''}`}
              title="Posts separate embeds for every enabled event"
              onClick={() => onDisplayMode('feed')}
            >
              <List size={13} />
              Event Feed
            </button>
          </div>
        </div>
        <CheckField checked={enabled} onChange={onEnabled} label="Enable Webhook" />
      </div>

      <div className="webhook-grid">
        <section className="panel" aria-label="Webhook destination">
          <div className="panel-head">
            <h3>{mode === 'webhook' ? 'Destination' : 'Discord Bot'}</h3>
          </div>

          <div className="form-stack" key={mode}>
            {mode === 'webhook' ? (
              <div className="field">
                <label htmlFor="webhook-url">Webhook URL</label>
                <div className="affix-input affix-input-icon">
                  <Link2 size={13} aria-hidden="true" />
                  <input
                    id="webhook-url"
                    className="control control-mono"
                    type="password"
                    autoComplete="off"
                    value={webhookUrl}
                    spellCheck={false}
                    placeholder="https://discord.com/api/webhooks/…"
                    onChange={(event) => onWebhookUrl(event.target.value)}
                  />
                </div>
              </div>
            ) : (
              <>
                <div className="field">
                  <label htmlFor="webhook-token">Bot token</label>
                  <div className="secret-input">
                    <input
                      id="webhook-token"
                      className="control control-mono"
                      type={showToken ? 'text' : 'password'}
                      value={botToken}
                      spellCheck={false}
                      autoComplete="off"
                      placeholder="Paste bot token"
                      onChange={(event) => onBotToken(event.target.value)}
                    />
                    <button
                      type="button"
                      className="secret-toggle"
                      aria-label={showToken ? 'Hide token' : 'Show token'}
                      title={showToken ? 'Hide token' : 'Show token'}
                      onClick={() => setShowToken((current) => !current)}
                    >
                      {showToken ? <EyeOff size={14} /> : <Eye size={14} />}
                    </button>
                  </div>
                </div>
                <div className="field">
                  <label htmlFor="webhook-channel">Channel ID</label>
                  <input
                    id="webhook-channel"
                    className="control control-mono"
                    type="text"
                    inputMode="numeric"
                    value={channelId}
                    spellCheck={false}
                    placeholder="Channel ID"
                    onChange={(event) =>
                      onChannelId(event.target.value.replace(/\D/g, '').slice(0, 24))
                    }
                  />
                </div>
              </>
            )}

            <div className="field">
              <label htmlFor="webhook-label">Account label</label>
              <input
                id="webhook-label"
                className="control"
                type="text"
                value={accountLabel}
                maxLength={32}
                spellCheck={false}
                placeholder="Optional (e.g. Main, Alt 1)"
                onChange={(event) => onAccountLabel(event.target.value.slice(0, 32))}
              />
              <span className="field-hint">Shown in webhook name.</span>
            </div>

            <div className="field">
              <label htmlFor="webhook-user">User ID</label>
              <input
                id="webhook-user"
                className="control control-mono"
                type="text"
                inputMode="numeric"
                value={userId}
                spellCheck={false}
                placeholder="Discord user ID"
                onChange={(event) => onUserId(event.target.value.replace(/\D/g, '').slice(0, 24))}
              />
              <span className="field-hint">Pinged for events with the bell icon on.</span>
            </div>

            <div className="webhook-actions">
              <button
                type="button"
                className="btn btn-accent"
                onClick={onTest}
                disabled={busy}
              >
                <Send size={12} />
                {busy && test?.kind === 'test' ? 'Sending…' : 'Test'}
              </button>
              <button
                type="button"
                className="btn"
                onClick={onPreviewAll}
                disabled={busy}
                title="Send every embed layout (plus a live card edit and sample PNGs) without pinging"
              >
                <Sparkles size={12} />
                {busy && test?.kind === 'preview' ? 'Sending All…' : 'Send All Previews'}
              </button>
            </div>
            {test && (
              <span className="field-hint delivery-result" data-ok={test.ok} role="status">{test.message}</span>
            )}
          </div>
        </section>

        <section className="panel" aria-label="Webhook events">
          <div className="panel-head webhook-events-head">
            <h3>Events</h3>
            <div className="webhook-preset-row">
              {PRESET_KEYS.map((key) => (
                <button
                  key={key}
                  type="button"
                  className="webhook-preset-btn"
                  onClick={() => onPreset(key)}
                >
                  {WEBHOOK_PRESETS[key].label}
                </button>
              ))}
              <span className="count-pill">{selectedCount} on</span>
            </div>
          </div>

          <div className="event-groups">
            {WEBHOOK_GROUPS.map((group) => {
              const items = WEBHOOK_EVENTS.filter((event) => event.group === group);
              return (
                <div key={group} className="event-group">
                  <div className="event-group-label">{group}</div>
                  <div className="event-grid">
                    {items.map((event) => {
                      const isOn = active(event.key);
                      const isDisabled = event.key === 'rewardScreenshot' && !events.runSummary;
                      const pingOn = Boolean(pings[event.key]);
                      return (
                        <div key={event.key} className="event-item">
                          <CheckField
                            checked={isOn}
                            disabled={isDisabled}
                            onChange={(value) => onEvent(event.key, value)}
                            label={event.label}
                          />
                          {event.canPing && (
                            <button
                              type="button"
                              className={`event-ping-btn${pingOn ? ' is-on' : ''}`}
                              disabled={!isOn}
                              aria-label={`${pingOn ? 'Disable' : 'Enable'} ping for ${event.label}`}
                              title={pingOn ? 'Pings User ID (click to mute)' : 'Muted (click to ping User ID)'}
                              onClick={() => onPing(event.key, !pingOn)}
                            >
                              {pingOn ? <Bell size={12} /> : <BellOff size={12} />}
                            </button>
                          )}
                        </div>
                      );
                    })}
                  </div>
                </div>
              );
            })}
          </div>
          <p className="panel-note">
            Live Card edits one status message every few seconds and keeps milestone embeds in history. Reward Screenshot and Live Quest Image attach Roblox UI (chat and names may be visible). Send All Previews mutes real pings.
          </p>
        </section>
      </div>
    </div>
  );
}
