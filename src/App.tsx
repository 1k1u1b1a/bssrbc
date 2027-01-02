import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
} from 'react';
import { Check } from 'lucide-react';
import { hasWebView, postToHost } from './bridge';
import { TitleBar } from './components/TitleBar';
import { Sidebar } from './components/Sidebar';
import { MainTab } from './components/MainTab';
import { AltsTab, type LinkState } from './components/AltsTab';
import { WebhookTab } from './components/WebhookTab';
import { LogsTab } from './components/LogsTab';
import { SettingsTab, type DriveTestAction, type DriveTestStatus, type Hotkeys, type OcrDiagnosticResult } from './components/SettingsTab';
import { RbcTab } from './components/RbcTab';
import { PlantersTab } from './components/PlantersTab';
import { defaultPlantersState, type PlantersState } from './plantersData';
import { uniquePriorities, type Priorities } from './priorities';
import {
  defaultBeePriorities,
  defaultUpgradeRules,
  questScores,
  upgradeScores,
  withUpgradeScores,
  type UpgradeRule,
} from './rbcData';
import {
  defaultWebhookEvents,
  defaultWebhookPings,
  EMPTY_DRIVES,
  FIELDS,
  INITIAL_ALTS,
  PRESETS,
  roundLimit,
  WEBHOOK_EVENTS,
  WEBHOOK_PRESETS,
  timeStamp,
  type BuyDriveKey,
  type DriveCounts,
  type LogEntry,
  type LogLevel,
  type PresetKey,
  type Status,
  type TabId,
  type WebhookDisplayMode,
  type WebhookEventKey,
  type WebhookMode,
  type WebhookPresetKey,
} from './data';


interface ToastMessage {
  id: number;
  message: string;
}

export function App() {
  const [tab, setTab] = useState<TabId>('main');

  const [status, setStatus] = useState<Status>('idle');
  const [paused, setPaused] = useState(false);
  const [stats, setStats] = useState<DriveCounts>(EMPTY_DRIVES);

  const [preset, setPreset] = useState<PresetKey>('blue');
  const questProfile = preset;
  const [questPriorities, setQuestPriorities] = useState<Record<string, Priorities>>({});

  const [link, setLink] = useState<LinkState>({ role: 'off', alts: INITIAL_ALTS });
  const [ipcName, setIpcName] = useState('');
  const [account, setAccount] = useState('');

  const [discordTest, setDiscordTest] = useState<{id: number; kind: 'test' | 'preview'; ok?: boolean; message: string} | null>(null);
  const [discordLoaded, setDiscordLoaded] = useState(!hasWebView());
  const [discordEnabled, setDiscordEnabled] = useState(false);
  const [webhookMode, setWebhookMode] = useState<WebhookMode>('webhook');
  const [webhookDisplayMode, setWebhookDisplayMode] = useState<WebhookDisplayMode>('live');
  const [webhookAccountLabel, setWebhookAccountLabel] = useState('');
  const [webhookUrl, setWebhookUrl] = useState('');
  const [botToken, setBotToken] = useState('');
  const [channelId, setChannelId] = useState('');
  const [userId, setUserId] = useState('');
  const [webhookEvents, setWebhookEvents] = useState<Record<WebhookEventKey, boolean>>(() =>
    defaultWebhookEvents(),
  );
  const [webhookPings, setWebhookPings] = useState<Record<WebhookEventKey, boolean>>(() =>
    defaultWebhookPings(),
  );

  const [logs, setLogs] = useState<LogEntry[]>([]);
  const nextLogId = useRef(1);
  const [autoScroll, setAutoScroll] = useState(true);
  const [saveLog, setSaveLog] = useState(true);
  const [maxLines, setMaxLines] = useState('1000');

  const [ground, setGround] = useState(false);
  const [aerial, setAerial] = useState(false);
  const [roundAim, setRoundAim] = useState(String(roundLimit(preset)));
  const [hiveSlot, setHiveSlot] = useState('1');
  const [privateServer, setPrivateServer] = useState('');
  const [launchMode, setLaunchMode] = useState('deeplink');
  const [moveSpeed, setMoveSpeed] = useState('29');
  const [hastyBeeIncluded, setHastyBeeIncluded] = useState(false);
  const [waitBetweenRounds, setWaitBetweenRounds] = useState('10');
  const [hotkeys, setHotkeys] = useState<Hotkeys>({ start: 'F1', pause: 'F2', stop: 'F3' });
  const [collectPass, setCollectPass] = useState(false);
  const [buyPasses, setBuyPasses] = useState(false);
  const [driveTest, setDriveTest] = useState<DriveTestStatus | null>(null);
  const [ocrResult, setOcrResult] = useState<OcrDiagnosticResult | null>(null);

  const [killMobsBeforeRun, setKillMobsBeforeRun] = useState(true);
  const [rerollR10Red, setRerollR10Red] = useState(false);
  const [useR10Stingers, setUseR10Stingers] = useState(false);
  const [saveRoofScreenshots, setSaveRoofScreenshots] = useState(false);
  const [stingersSlot, setStingersSlot] = useState(3);
  const [combatOverlay, setCombatOverlay] = useState(false);
  const [resumeRound, setResumeRound] = useState(0);
  const [gumdropsSlot, setGumdropsSlot] = useState(2);
  const [syncAltGumdrops, setSyncAltGumdrops] = useState(false);
  const [driveToBuy, setDriveToBuy] = useState<BuyDriveKey>('red');
  const [favFieldRed, setFavFieldRed] = useState('rose');
  const [favFieldBlue, setFavFieldBlue] = useState('pine-tree');
  const [favFieldWhite, setFavFieldWhite] = useState('spider');
  const [beePriorities, setBeePriorities] = useState<Record<string, number>>(() =>
    defaultBeePriorities('blue'),
  );
  const [upgradeRules, setUpgradeRules] = useState<Record<string, UpgradeRule>>(() =>
    defaultUpgradeRules(),
  );

  const [planters, setPlanters] = useState<PlantersState>(() => defaultPlantersState());
  const [plantersLoaded, setPlantersLoaded] = useState(false);

  const [toast, setToast] = useState<ToastMessage | null>(null);

  const notify = useCallback((message: string) => {
    setToast({ id: Date.now() + Math.random(), message });
  }, []);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), 2800);
    return () => window.clearTimeout(timer);
  }, [toast]);

  const displayLog = useCallback(
    (level: LogLevel, message: string) => {
      const limit = Number(maxLines) || 1000;
      const entry = { id: nextLogId.current++, time: timeStamp(), level, message };
      setLogs((current) => {
        const next = [...current, entry];
        return next.length > limit ? next.slice(next.length - limit) : next;
      });
    },
    [maxLines],
  );

  const [configLoaded, setConfigLoaded] = useState(false);

  useEffect(() => {
    const webview = window.chrome?.webview;
    if (!webview) return;

    const onMessage = (event: WebViewMessageEvent) => {
      let msg: unknown = event.data;
      if (typeof msg === 'string') {
        try {
          msg = JSON.parse(msg);
        } catch {
          return;
        }
      }
      if (typeof msg !== 'object' || msg === null || !('type' in msg)) return;
      const data = msg as Record<string, unknown>;

      if (data.type === 'log' && typeof data.level === 'string' && typeof data.message === 'string') {
        const lvl = (['INFO', 'SUCCESS', 'WARN', 'ERROR'].includes(data.level)
          ? data.level
          : 'INFO') as LogLevel;
        displayLog(lvl, data.message);
      } else if (data.type === 'logError' && typeof data.message === 'string') {
        displayLog('ERROR', data.message);
        notify(data.message);
      } else if (data.type === 'discordResult' && typeof data.message === 'string') {
        const message = data.message;
        setDiscordTest((test) => test && test.id === data.id ? { ...test, ok: Boolean(data.ok), message } : test);
      } else if (data.type === 'discordLoaded' && typeof data.config === 'object' && data.config !== null) {
        const d = data.config as Record<string, unknown>;
        setDiscordEnabled(d.enabled === true);
        if (d.mode === 'discord-bot' || d.mode === 'webhook') setWebhookMode(d.mode);
        if (d.displayMode === 'live' || d.displayMode === 'feed') setWebhookDisplayMode(d.displayMode);
        if (typeof d.accountLabel === 'string') setWebhookAccountLabel(d.accountLabel.slice(0, 32));
        if (typeof d.webhookUrl === 'string') setWebhookUrl(d.webhookUrl);
        if (typeof d.botToken === 'string') setBotToken(d.botToken);
        if (typeof d.channelId === 'string') setChannelId(d.channelId);
        if (typeof d.userId === 'string') setUserId(d.userId);
        if (typeof d.events === 'object' && d.events !== null) {
          const ev = d.events as Record<string, unknown>;
          const defaults = defaultWebhookEvents();
          setWebhookEvents(() => {
            const next = { ...defaults };
            for (const event of WEBHOOK_EVENTS) {
              if (typeof ev[event.key] === 'boolean') {
                next[event.key] = ev[event.key] as boolean;
              }
            }
            return next;
          });
        }
        if (typeof d.pings === 'object' && d.pings !== null) {
          const savedPings = d.pings as Record<string, unknown>;
          const defaults = defaultWebhookPings();
          setWebhookPings(() => {
            const next = { ...defaults };
            for (const event of WEBHOOK_EVENTS) {
              if (typeof savedPings[event.key] === 'boolean') {
                next[event.key] = savedPings[event.key] as boolean;
              }
            }
            return next;
          });
        }
        setDiscordLoaded(true);
      } else if (data.type === 'macroState' && typeof data.status === 'string') {
        if (data.status === 'idle') {
          setStatus('idle');
          setPaused(false);
        } else if (data.status === 'running') {
          setStatus('generating');
          setPaused(false);
        } else if (data.status === 'paused') {
          setStatus('generating');
          setPaused(true);
        }
      } else if (data.type === 'driveTestResult' && typeof data.message === 'string') {
        const message = data.message;
        setDriveTest((test) => test && { ...test, ok: Boolean(data.ok), message });
      } else if (data.type === 'ocrResult' && typeof data.target === 'string') {
        setOcrResult({
          target: data.target,
          ok: Boolean(data.ok),
          summary: typeof data.summary === 'string' ? data.summary : '',
          rawText: typeof data.rawText === 'string' ? data.rawText : '',
          time: timeStamp(),
        });
      } else if (data.type === 'altState' && data.state) {
        setLink(data.state as LinkState);
      } else if (data.type === 'statistics' && data.stats) {
        setStats(data.stats as DriveCounts);
      } else if (data.type === 'hiveClaimed' && typeof data.slot === 'number') {
        setHiveSlot(String(data.slot));
      } else if (data.type === 'plantersLoaded' && typeof data.state === 'object' && data.state !== null) {
        setPlanters(data.state as PlantersState);
        setPlantersLoaded(true);
      } else if (data.type === 'configLoaded' && typeof data.config === 'object' && data.config !== null) {
        setConfigLoaded(true);
        const available = data.ground === true;
        setGround(available);
        setAerial(available && data.aerial === true);
        const c = data.config as Record<string, unknown>;
        setSaveLog(c.save_log !== false);
        if (typeof c.preset === 'string' && Object.hasOwn(PRESETS, c.preset)) {
          setPreset(c.preset as PresetKey);
          setBeePriorities(defaultBeePriorities(c.preset as PresetKey));
        }
        const cap = roundLimit(c.preset as PresetKey, available);
        const aim = Number(c.round_aim);
        setRoundAim(String(Number.isInteger(aim) && aim > 0 ? Math.min(aim, cap) : cap));
        if (typeof c.alt_name === 'string') setAccount(c.alt_name.slice(0, 32));
        setSyncAltGumdrops(c.sync_alt_gumdrops === true);
        if (typeof c.hive_slot === 'string' && /^[1-6]$/.test(c.hive_slot)) setHiveSlot(c.hive_slot);
        if (typeof c.private_server === 'string') setPrivateServer(c.private_server);
        if (typeof c.launch_mode === 'string') setLaunchMode(c.launch_mode);
        if (typeof c.hotkey_start === 'string' && typeof c.hotkey_pause === 'string' && typeof c.hotkey_stop === 'string') {
          setHotkeys({ start: c.hotkey_start, pause: c.hotkey_pause, stop: c.hotkey_stop });
        }
        if (typeof c.move_speed === 'string') setMoveSpeed(c.move_speed);
        setHastyBeeIncluded(c.hasty_bee_included === true);
        setKillMobsBeforeRun(c.kill_mobs_before_run !== false);
        setRerollR10Red(available && c.reroll_r10_red === true);
        setUseR10Stingers(available && c.use_r10_stingers === true);
        setCombatOverlay(available && c.r10_combat_overlay === true);
        setSaveRoofScreenshots(available && c.save_roof_screenshots === true);
        if (typeof c.stingers_slot === 'number' && Number.isInteger(c.stingers_slot) && c.stingers_slot >= 1 && c.stingers_slot <= 7) setStingersSlot(c.stingers_slot);
        if (typeof c.resume_round === 'number' && Number.isInteger(c.resume_round) && c.resume_round >= 0 && c.resume_round <= (available ? 25 : 9)) setResumeRound(c.resume_round);
        if (typeof c.wait_between_rounds === 'number' && Number.isInteger(c.wait_between_rounds) && c.wait_between_rounds >= 0 && c.wait_between_rounds <= 60) {
          setWaitBetweenRounds(String(c.wait_between_rounds));
        } else {
          setWaitBetweenRounds('10');
        }
        if (typeof c.gumdrops_slot === 'number' && Number.isInteger(c.gumdrops_slot) && c.gumdrops_slot >= 1 && c.gumdrops_slot <= 7) setGumdropsSlot(c.gumdrops_slot);
        if (c.drive_to_buy === 'red' || c.drive_to_buy === 'white' || c.drive_to_buy === 'blue') {
          setDriveToBuy(c.drive_to_buy);
        }
        const validField = (val: unknown, fallback: string) =>
          typeof val === 'string' && FIELDS.some((f) => f.value === val) ? val : fallback;
        setFavFieldRed(validField(c.fav_field_red, 'rose'));
        setFavFieldBlue(validField(c.fav_field_blue, 'pine-tree'));
        setFavFieldWhite(validField(c.fav_field_white, 'spider'));
        setCollectPass(c.collect_robo_pass === true);
        setBuyPasses(c.buy_robo_passes === true);
        if (typeof c.quest_priorities === 'object' && c.quest_priorities !== null) {
          const saved = c.quest_priorities as Record<string, Priorities>;
          setQuestPriorities(Object.fromEntries(
            Object.entries(saved).map(([profile, scores]) => [profile, questScores(profile, scores)]),
          ));
        }
        if (typeof c.bee_priorities === 'object' && c.bee_priorities !== null) {
          const loaded = c.bee_priorities as Record<string, number>;
          if (Object.keys(loaded).length > 0) {
            setBeePriorities((prev) => uniquePriorities(Object.fromEntries(
              Object.keys(prev).map((id) => [id, loaded[id] ?? prev[id]]),
            )));
          }
        }
        if (typeof c.upgrade_rules === 'object' && c.upgrade_rules !== null) {
          const loaded = c.upgrade_rules as Record<
            string,
            { enabled?: boolean; lock_next_round?: boolean; priority?: number }
          >;
          if (Object.keys(loaded).length > 0) {
            setUpgradeRules((prev) => {
              const next = { ...prev };
              for (const [id, rule] of Object.entries(loaded)) {
                if (next[id] && rule) {
                  next[id] = {
                    enabled: Boolean(rule.enabled),
                    lockNextRound: Boolean(rule.lock_next_round),
                    priority: typeof rule.priority === 'number' ? rule.priority : next[id].priority,
                  };
                }
              }
              return withUpgradeScores(next, uniquePriorities(upgradeScores(next)));
            });
          }
        }
      }
    };

    webview.addEventListener('message', onMessage);
    return () => webview.removeEventListener('message', onMessage);
  }, [displayLog, notify]);

  useEffect(() => {
    if (hasWebView()) postToHost({ type: 'ui', action: 'ready' });
  }, []);

  useEffect(() => {
    if (!plantersLoaded || !hasWebView()) return;
    const timer = window.setTimeout(() => {
      postToHost({ type: 'plantersConfig', state: planters });
    }, 200);
    return () => window.clearTimeout(timer);
  }, [plantersLoaded, planters]);

  useEffect(() => {
    if (!configLoaded || !hasWebView()) return;
    postToHost({
      type: 'config',
      config: {
        preset,
        round_aim: roundAim,
        hive_slot: hiveSlot,
        private_server: privateServer,
        launch_mode: launchMode,
        hotkey_start: hotkeys.start,
        hotkey_pause: hotkeys.pause,
        hotkey_stop: hotkeys.stop,
        move_speed: moveSpeed,
        hasty_bee_included: hastyBeeIncluded,
        kill_golden_cogmower: false,
        kill_mobs_before_run: killMobsBeforeRun,
        reroll_r10_red: rerollR10Red,
        use_r10_stingers: useR10Stingers,
        r10_combat_overlay: combatOverlay,
        save_roof_screenshots: saveRoofScreenshots,
        save_log: saveLog,
        stingers_slot: stingersSlot,
        resume_round: resumeRound,
        wait_between_rounds: waitBetweenRounds === '' ? 10 : Math.min(60, Math.max(0, Number(waitBetweenRounds))),
        gumdrops_slot: gumdropsSlot,
        sync_alt_gumdrops: syncAltGumdrops,
        alt_name: account,
        drive_to_buy: driveToBuy,
        fav_field_red: favFieldRed,
        fav_field_blue: favFieldBlue,
        fav_field_white: favFieldWhite,
        collect_robo_pass: collectPass,
        buy_robo_passes: buyPasses,
        quest_priorities: questPriorities,
        bee_priorities: beePriorities,
        upgrade_rules: Object.fromEntries(
          Object.entries(upgradeRules).map(([id, rule]) => [
            id,
            {
              enabled: rule.enabled,
              lock_next_round: rule.lockNextRound,
              priority: rule.priority,
            },
          ]),
        ),
      },
    });
  }, [
    configLoaded,
    saveLog,
    preset,
    roundAim,
    hiveSlot,
    privateServer,
    launchMode,
    hotkeys,
    moveSpeed,
    hastyBeeIncluded,
    killMobsBeforeRun,
    rerollR10Red,
    useR10Stingers,
    saveRoofScreenshots,
    stingersSlot,
    combatOverlay,
    resumeRound,
    waitBetweenRounds,
    gumdropsSlot,
    syncAltGumdrops,
    account,
    driveToBuy,
    favFieldRed,
    favFieldBlue,
    favFieldWhite,
    collectPass,
    buyPasses,
    questPriorities,
    beePriorities,
    upgradeRules,
  ]);

  const handleStart = () => {
    if (status === 'generating') return;
    if (!hasWebView()) return notify('Start requires the desktop app.');
    if (!configLoaded) return notify('Waiting for settings to load.');
    postToHost({ type: 'macro', action: 'start' });
  };

  const handlePause = () => {
    if (status !== 'generating') return;
    if (hasWebView()) {
      postToHost({ type: 'macro', action: 'pause' });
    }
  };

  const handleStop = () => {
    if (status === 'idle') return;
    if (hasWebView()) {
      postToHost({ type: 'macro', action: 'stop' });
    }
    notify('Stop requested.');
  };


  const handlePresetChange = (next: PresetKey) => {
    if (next === preset) return;
    setPreset(next);
    setRoundAim(String(roundLimit(next, ground)));
    setBeePriorities(defaultBeePriorities(next));
    notify(`Preset: ${PRESETS[next].label}.`);
  };

  const handleLink = (action: string, id?: string, field?: string) => {
    if (!hasWebView()) return notify('IPC requires the desktop app.');
    postToHost({ type: 'alts', action, id, field, key: ipcName.trim(), account });
  };

  const handleWebhookEvent = (key: WebhookEventKey, value: boolean) => {
    setWebhookEvents((current) => ({ ...current, [key]: value }));
  };

  const handleWebhookPing = (key: WebhookEventKey, value: boolean) => {
    setWebhookPings((current) => ({ ...current, [key]: value }));
  };

  const handleWebhookPreset = (presetKey: WebhookPresetKey) => {
    const enabledKeys = new Set<WebhookEventKey>(WEBHOOK_PRESETS[presetKey].events);
    setWebhookEvents(
      Object.fromEntries(
        WEBHOOK_EVENTS.map((event) => [event.key, enabledKeys.has(event.key)]),
      ) as Record<WebhookEventKey, boolean>,
    );
    notify(`Webhook preset: ${WEBHOOK_PRESETS[presetKey].label}.`);
  };

  const updateDiscord = useCallback((action: 'save' | 'test' | 'preview') => {
    if (!hasWebView()) {
      if (action !== 'save') notify('Discord requires the desktop app.');
      return;
    }
    const id = action === 'save' ? undefined : Date.now();
    if (action === 'test' && id) setDiscordTest({ id, kind: 'test', message: 'Sending test…' });
    else if (action === 'preview' && id) setDiscordTest({ id, kind: 'preview', message: 'Sending all preview embeds…' });
    else setDiscordTest((current) => current && current.ok === undefined ? current : null);
    postToHost({
      type: 'discord',
      testId: action === 'test' ? id : undefined,
      previewAllId: action === 'preview' ? id : undefined,
      enabled: discordEnabled,
      mode: webhookMode,
      displayMode: webhookDisplayMode,
      accountLabel: webhookAccountLabel.trim(),
      webhookUrl: webhookUrl.trim(),
      botToken: botToken.trim(),
      channelId,
      userId,
      events: webhookEvents,
      pings: webhookPings,
    });
  }, [discordEnabled, webhookMode, webhookDisplayMode, webhookAccountLabel, webhookUrl, botToken, channelId, userId, webhookEvents, webhookPings]);

  useEffect(() => {
    if (!discordLoaded) return;
    const timer = window.setTimeout(() => updateDiscord('save'), 250);
    return () => window.clearTimeout(timer);
  }, [discordLoaded, updateDiscord]);

  const handleMaxLines = (value: string) => {
    setMaxLines(value);
    const limit = Number(value) || 1000;
    setLogs((current) => (current.length > limit ? current.slice(current.length - limit) : current));
  };

  const handleClearLogs = () => {
    setLogs([]);
    notify('Log view cleared.');
  };

  const handleOpenLogFolder = () => {
    if (!hasWebView()) return notify('Log files require the desktop app.');
    postToHost({ type: 'openLogFolder' });
  };

  const handleHotkey = (key: keyof Hotkeys, value: string) => {
    setHotkeys((current) => ({ ...current, [key]: value }));
  };

  const handleDriveTest = (action: DriveTestAction) => {
    if (!hasWebView()) return notify('Drive tests require the desktop app.');
    if (status !== 'idle' || (driveTest && driveTest.ok === undefined)) return;
    setDriveTest({ action, message: `Keep Roblox visible. Press ${hotkeys.stop} to stop the test.` });
    postToHost({ type: 'driveTest', action, drive: driveToBuy });
  };

  const handleTestOcr = (
    target: 'top_prompt' | 'quests' | 'bees' | 'quest_complete' | 'ai_model' | 'aerial_model' | 'target_overlay' | 'target_chase' | 'smiley_stand' | 'haste_overlay' | 'sprinkler_pixel',
  ) => {
    if (!hasWebView()) {
      notify('Run inside the desktop app to test Windows OCR on Roblox.');
      return;
    }
    postToHost({ type: 'ocr', action: 'test', target });
  };

  const theme = PRESETS[preset];
  const themeVars = {
    '--accent': theme.hex,
    '--accent-rgb': theme.rgb,
    '--bg': theme.bg,
    '--bg-deep': theme.bgDeep,
  } as CSSProperties;

  return (
    <div className="app" style={themeVars} data-preset={preset}>
      <TitleBar />

      <Sidebar activeTab={tab} status={status} paused={paused} pendingAlts={link.pending?.length ?? 0} onSelect={setTab} />

      <main className="workspace">
        <div className="tab-swap" key={tab}>
          {tab === 'main' && (
            <MainTab
              altSession={link.role === 'alt' || link.role === 'connecting' || link.role === 'requesting'}
              status={status}
              paused={paused}
              stats={stats}
              preset={preset}
              onPresetChange={handlePresetChange}
              hotkeys={hotkeys}
              onStart={handleStart}
              onPause={handlePause}
              onStop={handleStop}
            />
          )}

          {tab === 'planters' && (
            <PlantersTab
              state={planters}
              running={status !== 'idle'}
              onChange={(updater) => setPlanters((prev) => updater(prev))}
              onAction={(payload) => {
                if (!hasWebView()) return notify('Planter actions require the desktop app.');
                postToHost({ type: 'plantersConfig', state: planters });
                postToHost({ type: 'plantersAction', ...payload });
              }}
              onReadNectars={() => {
                if (!hasWebView()) return notify('Reading nectars requires the desktop app.');
                postToHost({ type: 'plantersRun', action: 'readNectars' });
              }}
            />
          )}

          {tab === 'alts' && (
            <AltsTab
              link={link}
              ipcName={ipcName}
              onIpcName={setIpcName}
              account={account}
              onAccount={setAccount}
              onAction={handleLink}
              syncAltGumdrops={syncAltGumdrops}
              onGumdropsSlot={(id, slot) => postToHost({ type: 'alts', action: 'gumdropsSlot', id, slot })}
            />
          )}

          {tab === 'webhook' && (
            <WebhookTab
              mode={webhookMode}
              onMode={setWebhookMode}
              displayMode={webhookDisplayMode}
              onDisplayMode={setWebhookDisplayMode}
              accountLabel={webhookAccountLabel}
              onAccountLabel={setWebhookAccountLabel}
              webhookUrl={webhookUrl}
              onWebhookUrl={setWebhookUrl}
              botToken={botToken}
              onBotToken={setBotToken}
              channelId={channelId}
              onChannelId={setChannelId}
              userId={userId}
              onUserId={setUserId}
              events={webhookEvents}
              onEvent={handleWebhookEvent}
              pings={webhookPings}
              onPing={handleWebhookPing}
              onPreset={handleWebhookPreset}
              enabled={discordEnabled}
              onEnabled={setDiscordEnabled}
              test={discordTest}
              onTest={() => updateDiscord('test')}
              onPreviewAll={() => updateDiscord('preview')}
            />
          )}

          {tab === 'logs' && (
            <LogsTab
              logs={logs}
              autoScroll={autoScroll}
              saveLog={saveLog}
              maxLines={maxLines}
              onAutoScroll={setAutoScroll}
              onSaveLog={setSaveLog}
              onMaxLines={handleMaxLines}
              onClear={handleClearLogs}
              onOpenFolder={handleOpenLogFolder}
            />
          )}

          {tab === 'settings' && (
            <SettingsTab
              ground={ground}
              aerial={aerial}
              preset={preset}
              onPresetChange={handlePresetChange}
              roundAim={roundAim}
              onRoundAim={setRoundAim}
              hiveSlot={hiveSlot}
              onHiveSlot={setHiveSlot}
              privateServer={privateServer}
              onPrivateServer={setPrivateServer}
              launchMode={launchMode}
              onLaunchMode={setLaunchMode}
              moveSpeed={moveSpeed}
              onMoveSpeed={setMoveSpeed}
              hastyBeeIncluded={hastyBeeIncluded}
              onHastyBeeIncluded={setHastyBeeIncluded}
              waitBetweenRounds={waitBetweenRounds}
              onWaitBetweenRounds={setWaitBetweenRounds}
              hotkeys={hotkeys}
              onHotkey={handleHotkey}
              ocrResult={ocrResult}
              onTestOcr={handleTestOcr}
              drive={driveToBuy}
              onDrive={setDriveToBuy}
              onDriveTest={handleDriveTest}
              driveTest={driveTest}
              running={status !== 'idle'}
            />
          )}

          {tab === 'rbc' && (
            <RbcTab
              ground={ground}
              preset={preset}
              collectPass={collectPass}
              onCollectPass={setCollectPass}
              buyPasses={buyPasses}
              onBuyPasses={setBuyPasses}
              killMobsBeforeRun={killMobsBeforeRun}
              onKillMobsBeforeRun={setKillMobsBeforeRun}
              rerollR10Red={rerollR10Red}
              onRerollR10Red={setRerollR10Red}
              useR10Stingers={useR10Stingers}
              saveRoofScreenshots={saveRoofScreenshots}
              onSaveRoofScreenshots={setSaveRoofScreenshots}
              onUseR10Stingers={(value) => {
                setUseR10Stingers(value);
              }}
              stingersSlot={stingersSlot}
              onStingersSlot={setStingersSlot}
              combatOverlay={combatOverlay}
              onCombatOverlay={setCombatOverlay}
              resumeRound={resumeRound}
              onResumeRound={(value) => {
                setResumeRound(value);
              }}
              gumdropsSlot={gumdropsSlot}
              syncAltGumdrops={syncAltGumdrops}
              onSyncAltGumdrops={setSyncAltGumdrops}
              driveToBuy={driveToBuy}
              favFieldRed={favFieldRed}
              favFieldBlue={favFieldBlue}
              favFieldWhite={favFieldWhite}
              onFavFieldRed={(val) => {
                setFavFieldRed(val);
              }}
              onFavFieldBlue={(val) => {
                setFavFieldBlue(val);
              }}
              onFavFieldWhite={(val) => {
                setFavFieldWhite(val);
              }}
              questPriorities={questPriorities[questProfile] ?? questScores(questProfile)}
              onQuestPriorities={(scores) =>
                setQuestPriorities((prev) => ({ ...prev, [questProfile]: scores }))
              }
              onResetQuests={() => {
                setQuestPriorities((prev) => ({ ...prev, [questProfile]: questScores(questProfile) }));
                notify('Restored default quest priorities.');
              }}
              beePriorities={beePriorities}
              upgradeRules={upgradeRules}
              onGumdropsSlot={setGumdropsSlot}
              onDriveToBuy={(value) => {
                setDriveToBuy(value);
              }}
              onBeePriorities={setBeePriorities}
              onUpgradePriorities={(scores) =>
                setUpgradeRules((prev) => withUpgradeScores(prev, scores))
              }
              onUpgradeRule={(id, patch) =>
                setUpgradeRules((prev) => ({
                  ...prev,
                  [id]: { ...prev[id], ...patch },
                }))
              }
              onResetBees={() => {
                setBeePriorities(defaultBeePriorities(preset));
                notify(`Loaded ${PRESETS[preset].label} Hive bee priorities.`);
              }}
              onResetUpgrades={() => {
                setUpgradeRules(defaultUpgradeRules());
                notify('Loaded default upgrade rules.');
              }}
            />
          )}
        </div>
      </main>

      {toast && (
        <div className="toast" key={toast.id} role="status">
          <span className="toast-icon" aria-hidden="true">
            <Check size={14} strokeWidth={3} />
          </span>
          <span>{toast.message}</span>
        </div>
      )}
    </div>
  );
}
