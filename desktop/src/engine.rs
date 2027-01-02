use std::{
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

use crate::{
    alts::Activity,
    paths::FieldId,
    reports::{set_live_quest_enabled, Discord, ProcessState, Reports, RunMeta, RunReport, Totals},
    robo_cycle::{gathering::Pattern, run_alt, smart_drives::diagnostics as drive_tests, RunEvent},
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use tao::event_loop::EventLoopProxy;

use crate::{
    cogmower_watch::{CogmowerWatch, LogFn},
    config::{load_config, save_config, MacroConfig},
    detector::YoloDetector,
    hotkeys::{self, Bindings},
    input,
    joiner::{ensure_in_game_and_hive, StartPosition},
    ocr::WinOcr,
    quests::{check_quest_completion, read_and_evaluate_quests, HivePreset},
    rbc::{inspect_bee_cards, DriveToBuy},
    roblox::{
        capture_client_region, capture_window_client, find_roblox_window, ocr_1080_region,
        RobloxWindow,
    },
    robo_cycle::{run_rbc_challenge, ChallengeSettings, ChallengeStart},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MacroStatus {
    Idle,
    Running,
    Paused,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum HostEvent {
    Log {
        level: String,
        message: String,
    },
    LogError {
        message: String,
    },
    MacroState {
        status: MacroStatus,
    },
    HiveClaimed {
        slot: u8,
    },
    Statistics {
        stats: Totals,
    },
    RoundProgress {
        round: u32,
        aim: u32,
    },
    DiscordResult {
        id: u64,
        ok: bool,
        message: String,
    },
    DiscordLoaded {
        config: Discord,
    },
    AltState {
        state: Value,
    },
    ConfigLoaded {
        ground: bool,
        aerial: bool,
        config: MacroConfig,
    },
    PlantersLoaded {
        state: crate::planters::config::PlantersState,
    },
    DriveTestResult {
        ok: bool,
        message: String,
    },
    OcrResult {
        target: String,
        ok: bool,
        summary: String,
        #[serde(rename = "rawText")]
        raw_text: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrTestTarget {
    TopPrompt,
    Quests,
    Bees,
    QuestComplete,
    AiModel,
    AerialModel,
    TargetChase,
    TargetOverlay,
    SmileyStand,
    HasteOverlay,
    SprinklerPixel,
}

impl OcrTestTarget {
    pub fn from_str(s: &str) -> Self {
        match s {
            "quests" => Self::Quests,
            "bees" => Self::Bees,
            "quest_complete" => Self::QuestComplete,
            "ai_model" => Self::AiModel,
            "aerial_model" => Self::AerialModel,
            "target_chase" => Self::TargetChase,
            "target_overlay" => Self::TargetOverlay,
            "smiley_stand" => Self::SmileyStand,
            "haste_overlay" => Self::HasteOverlay,
            "sprinkler_pixel" => Self::SprinklerPixel,
            _ => Self::TopPrompt,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TopPrompt => "Top Prompt (760, 0, 400, 125)",
            Self::Quests => "Quest Cards (703, 334, 510, 375)",
            Self::Bees => "Bee Picker (650, 320, 620, 420)",
            Self::QuestComplete => "Quest Tracker (1550, 380, 365, 260 + checks)",
            Self::AiModel => "AI Model (model/best.onnx)",
            Self::AerialModel => "Aerial AI Model (model/aerial.onnx)",
            Self::TargetChase => "Target Chase Test (2 Orange → Neon)",
            Self::TargetOverlay => "Target Template Overlay",
            Self::SmileyStand => "Smiley Test (Stand 2.15s → Next)",
            Self::HasteOverlay => "Live Haste & Movespeed Overlay",
            Self::SprinklerPixel => "Align Sprinkler (Color Pixel)",
        }
    }
}

pub enum EngineCommand {
    Start(bool),
    Pause,
    Stop,
    Ready,
    Link(Value),
    Links(Value),
    Follow(Option<(FieldId, Pattern)>, bool),
    AltGathering,
    ApplyPending,
    Discord(Discord),
    Event(RunEvent),
    UpdateConfig(MacroConfig),
    UpdatePlanters(crate::planters::config::PlantersState),
    PlantersAction(Value),
    ReadNectars,
    TestDrive(drive_tests::Request),
    DriveTestDone(Result<String, String>),
    TestOcr(OcrTestTarget),
    CycleDone { ok: bool },
}

pub struct MacroEngine {
    tx: Sender<EngineCommand>,
    proxy: EventLoopProxy<HostEvent>,
}

impl MacroEngine {
    pub fn spawn(proxy: EventLoopProxy<HostEvent>) -> Self {
        let (tx, rx) = mpsc::channel::<EngineCommand>();
        let bindings = Arc::new(Mutex::new(Bindings::from_config(&load_config())));
        hotkeys::spawn(tx.clone(), Arc::clone(&bindings));
        let self_tx = tx.clone();
        let loop_proxy = proxy.clone();
        thread::spawn(move || engine_loop(rx, self_tx, loop_proxy, bindings));
        Self { tx, proxy }
    }

    pub fn proxy(&self) -> EventLoopProxy<HostEvent> {
        self.proxy.clone()
    }

    pub fn send(&self, cmd: EngineCommand) {
        let _ = self.tx.send(cmd);
    }
}

#[derive(Default)]
struct LogFilter(std::collections::VecDeque<(Instant, String, String)>);

impl LogFilter {
    fn accept(&mut self, now: Instant, level: &str, message: &str) -> bool {
        if level == "INFO"
            && (message.contains("base speed.")
                || ![
                    "Challenge run ",
                    "Round ",
                    "Run ",
                    "Alt gathering",
                    "Resuming ",
                    "Target reached",
                    "Macro ",
                    "Entered ",
                    "Roblox regained focus",
                    "Checking the free Robo Pass",
                    "Planter",
                    "R10: checking",
                ]
                .iter()
                .any(|prefix| message.starts_with(prefix)))
        {
            return false;
        }
        self.0
            .retain(|(t, _, _)| now.duration_since(*t) < Duration::from_secs(8));
        if self.0.iter().any(|(_, l, m)| l == level && m == message) {
            return false;
        }
        if self.0.len() >= 128 {
            self.0.pop_front();
        }
        self.0
            .push_back((now, level.to_owned(), message.to_owned()));
        true
    }
}

#[test]
fn log_filter_keeps_milestones_and_limits_repetition() {
    let mut filter = LogFilter::default();
    let now = Instant::now();
    assert!(!filter.accept(now, "INFO", "Taking step 345"));
    assert!(filter.accept(now, "INFO", "Round 1 started."));
    assert!(filter.accept(now, "WARN", "Disconnected"));
    assert!(filter.accept(now, "ERROR", "Disconnected"));
    assert!(!filter.accept(now, "WARN", "Disconnected"));
    assert!(filter.accept(now + Duration::from_secs(8), "WARN", "Disconnected"));
}

fn emit_log(proxy: &EventLoopProxy<HostEvent>, level: &str, message: impl Into<String>) {
    static FILTER: std::sync::LazyLock<Mutex<LogFilter>> =
        std::sync::LazyLock::new(Default::default);
    let message = message.into();
    if !FILTER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .accept(Instant::now(), level, &message)
    {
        return;
    }
    let _ = proxy.send_event(HostEvent::Log {
        level: level.to_string(),
        message,
    });
}

fn emit_status(proxy: &EventLoopProxy<HostEvent>, status: MacroStatus) {
    let _ = proxy.send_event(HostEvent::MacroState { status });
}

#[derive(Clone)]
struct CaptureFlags {
    cactus_local: Arc<AtomicBool>,
    rewards: Arc<AtomicBool>,
}

const FAILURES_BEFORE_REJOIN: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RejoinDecision {
    Retry,
    Rejoin { reconnect: u32, delay_ms: u64 },
}

#[derive(Debug, Default)]
struct RejoinPolicy {
    failures: u32,
    reconnects: u32,
    recover_rewards: bool,
}

impl RejoinPolicy {
    fn challenge_start(
        &mut self,
        position: StartPosition,
        preferred: u8,
    ) -> Result<(u8, ChallengeStart), String> {
        match position {
            StartPosition::Hive(slot) => {
                Ok((slot, ChallengeStart::Hive))
            }
            StartPosition::Quests(Some(round)) => {
                self.recover_rewards = false;
                Ok((preferred.clamp(1, 6), ChallengeStart::Quests(round)))
            }
            StartPosition::Quests(None) => Err(
                "Quest cards are open, but the round number is unreadable. Leaving the challenge open.".into(),
            ),
        }
    }

    fn reset_after_healthy_run(&mut self, elapsed: Duration) {
        if elapsed > Duration::from_secs(120) {
            self.reconnects = 0;
            self.failures = 0;
        }
    }

    fn backoff_ms(reconnect: u32) -> u64 {
        match reconnect {
            0 | 1 => 1500,
            2 => 3000,
            3 => 5000,
            4 => 10_000,
            _ => 15_000,
        }
    }

    fn record_disconnect(&mut self, recover_rewards: bool) -> RejoinDecision {
        self.failures = 0;
        self.reconnects = self.reconnects.saturating_add(1);
        self.recover_rewards |= recover_rewards;
        RejoinDecision::Rejoin {
            reconnect: self.reconnects,
            delay_ms: Self::backoff_ms(self.reconnects),
        }
    }

    fn record_failure(&mut self, recover_rewards: bool) -> RejoinDecision {
        self.failures += 1;
        if self.failures < FAILURES_BEFORE_REJOIN {
            return RejoinDecision::Retry;
        }
        self.failures = 0;
        self.reconnects = self.reconnects.saturating_add(1);
        self.recover_rewards |= recover_rewards;
        RejoinDecision::Rejoin {
            reconnect: self.reconnects,
            delay_ms: Self::backoff_ms(self.reconnects),
        }
    }
}

fn spawn_run(
    cfg: MacroConfig,
    detector: Option<Arc<Mutex<YoloDetector>>>,
    planters: Arc<Mutex<crate::planters::config::PlantersState>>,
    tx: Sender<EngineCommand>,
    log: LogFn,
    alt: Option<(FieldId, Pattern)>,
    reset_first: bool,
    gate: CaptureFlags,
) {
    thread::spawn(move || {
        let run = || -> Result<bool, String> {
            let ocr = WinOcr::new()?;
            let speed = cfg
                .move_speed
                .parse::<f64>()
                .ok()
                .filter(|v| *v > 0.0 && *v <= 100.0)
                .unwrap_or(29.0);
            let mut preferred = cfg.hive_slot.parse().unwrap_or(1);
            let mut policy = RejoinPolicy::default();
            let mut initial_reset = reset_first;
            let resume_pending = Arc::new(AtomicBool::new(cfg.resume_round > 0));
            let handle_rejoin = |tx: &Sender<EngineCommand>,
                                 log: &LogFn,
                                 reason: &str,
                                 reconnect: u32,
                                 delay_ms: u64|
             -> bool {
                input::release_all_keys();
                input::left_button(false);
                let _ = tx.send(EngineCommand::Event(RunEvent::Disconnected));
                let _ = tx.send(EngineCommand::Event(RunEvent::Fields(Vec::new())));
                log(
                    "WARN",
                    format!(
                        "{reason} Rejoining Roblox (attempt #{reconnect}, wait {:.1}s).",
                        delay_ms as f64 / 1000.0
                    ),
                );
                crate::joiner::close_roblox();
                input::hyper_sleep(delay_ms);
                !input::stop_requested()
            };
            loop {
                if let Some(existing) = find_roblox_window() {
                    if let Some((resized_win, (mw, mh), is_1080p, resized)) =
                        crate::roblox::maximize_roblox_window(existing.hwnd)
                    {
                        if alt.is_none() && crate::robo_cycle::active_round_open(&resized_win) {
                            return Err("An RBC round is still active. Finish or quit it before starting a new challenge.".into());
                        }
                        if !is_1080p {
                            if alt.is_some() {
                                log(
                                    "INFO",
                                    format!(
                                        "Alt session using {mw}x{mh} display (Roblox {}x{}).",
                                        resized_win.width, resized_win.height
                                    ),
                                );
                            } else {
                                log(
                                    "WARN",
                                    format!(
                                        "Display is {mw}x{mh} instead of 1920x1080. Maximized Roblox to {}x{} — set display/RDP resolution to 1920x1080 for reliable OCR and clicks.",
                                        resized_win.width, resized_win.height
                                    ),
                                );
                            }
                        } else if resized {
                            log(
                                "INFO",
                                format!(
                                    "Maximized Roblox to {}x{} on 1920x1080 display.",
                                    resized_win.width, resized_win.height
                                ),
                            );
                        }
                    }
                }
                let (mut rbx, position) = match ensure_in_game_and_hive(
                    &ocr,
                    &cfg.private_server,
                    &cfg.launch_mode,
                    preferred,
                    speed,
                    std::mem::take(&mut initial_reset),
                    alt.is_some(),
                    &mut |lvl, msg| {
                        if policy.reconnects == 0 && msg.to_ascii_lowercase().contains("disconnect")
                        {
                            let _ = tx.send(EngineCommand::Event(RunEvent::Disconnected));
                        }
                        log(lvl, msg)
                    },
                ) {
                    Ok(pair) => pair,
                    Err(e) => {
                        if input::stop_requested() {
                            return Ok(false);
                        }
                        match policy.record_failure(true) {
                            RejoinDecision::Retry => {
                                log(
                                    "WARN",
                                    format!(
                                        "Join/hive claim failed ({}/{}): {e}. Retrying...",
                                        policy.failures, FAILURES_BEFORE_REJOIN
                                    ),
                                );
                                input::hyper_sleep(2000);
                                continue;
                            }
                            RejoinDecision::Rejoin {
                                reconnect,
                                delay_ms,
                            } => {
                                if !handle_rejoin(
                                    &tx,
                                    &log,
                                    &format!(
                                        "{FAILURES_BEFORE_REJOIN} consecutive failures ({e})."
                                    ),
                                    reconnect,
                                    delay_ms,
                                ) {
                                    return Ok(false);
                                }
                                continue;
                            }
                        }
                    }
                };
                if let Some((fresh, (mw, mh), is_1080p, resized)) =
                    crate::roblox::maximize_roblox_window(rbx.hwnd)
                {
                    if !is_1080p {
                        if alt.is_some() {
                            log(
                                "INFO",
                                format!(
                                    "Alt session using {mw}x{mh} display (Roblox {}x{}).",
                                    fresh.width, fresh.height
                                ),
                            );
                        } else {
                            log(
                                "WARN",
                                format!(
                                    "Display is {mw}x{mh} instead of 1920x1080. Using {}x{}.",
                                    fresh.width, fresh.height
                                ),
                            );
                        }
                    } else if resized {
                        log(
                            "INFO",
                            format!(
                                "Maximized Roblox to {}x{} on 1920x1080 display.",
                                fresh.width, fresh.height
                            ),
                        );
                    }
                    rbx = fresh;
                }
                let resume_round = if resume_pending.load(Ordering::Acquire) {
                    cfg.resume_round.min(25)
                } else {
                    0
                };
                let position = match position {
                    StartPosition::Quests(None) if resume_round > 0 => {
                        StartPosition::Quests(Some(resume_round))
                    }
                    other => other,
                };
                let (slot, start) = policy.challenge_start(position, preferred)?;
                if detector.is_none() && matches!(start, ChallengeStart::Quests(n) if n > 10) {
                    return Err("This round requires a local Cogmower model.".into());
                }
                if start == ChallengeStart::Hive {
                    let _ = tx.send(EngineCommand::Event(RunEvent::Hive(slot)));
                }
                if input::stop_requested() {
                    return Ok(false);
                }
                let _buffs = input::hud::watch_buffs(&rbx);
                preferred = slot;
                if alt.is_none() && start == ChallengeStart::Hive {
                    let expect = std::mem::take(&mut policy.recover_rewards);
                    if !crate::rbc::reward_dialog::claim_after_hive_claim(&ocr, &rbx, &log, expect)
                    {
                        if input::stop_requested() {
                            return Ok(false);
                        }
                        match policy.record_failure(true) {
                            RejoinDecision::Retry => {
                                log(
                                    "WARN",
                                    format!(
                                        "Could not clear post-hive rewards/summary ({}/{}). Retrying...",
                                        policy.failures, FAILURES_BEFORE_REJOIN
                                    ),
                                );
                                input::hyper_sleep(1500);
                                continue;
                            }
                            RejoinDecision::Rejoin {
                                reconnect,
                                delay_ms,
                            } => {
                                if !handle_rejoin(
                                    &tx,
                                    &log,
                                    &format!(
                                        "{FAILURES_BEFORE_REJOIN} consecutive failures clearing rewards/summary."
                                    ),
                                    reconnect,
                                    delay_ms,
                                ) {
                                    return Ok(false);
                                }
                                continue;
                            }
                        }
                    }
                }
                let active = Arc::new(AtomicBool::new(false));
                let started = Instant::now();
                let ok = if let Some((field, shape)) = alt {
                    crate::monitor::guarded(&rbx, &log, || loop {
                        let result = run_alt(
                            &ocr,
                            &rbx,
                            detector.as_deref(),
                            field,
                            shape,
                            slot,
                            speed,
                            &log,
                            &|| crate::alts::gumdrops_for(field),
                            || {
                                let _ = tx.send(EngineCommand::AltGathering);
                            },
                        );
                        if !crate::paths::resume_after_death(&ocr, &rbx) {
                            break result;
                        }
                        log("INFO", format!("Alt respawned. Returning to {field:?}."));
                    })
                } else {
                    let events = tx.clone();
                    let running = active.clone();
                    let pending = resume_pending.clone();
                    let settings = ChallengeSettings {
                        planters: Arc::clone(&planters),
                        reward_screenshots: gate.rewards.clone(),
                        event: Arc::new(move |e| {
                            match &e {
                                RunEvent::Round { .. } => {
                                    pending.store(false, Ordering::Release);
                                    running.store(true, Ordering::Release);
                                }
                                RunEvent::Summary(_) => running.store(false, Ordering::Release),
                                _ => {}
                            }
                            let _ = events.send(EngineCommand::Event(e));
                        }),
                        collect_pass: cfg.collect_robo_pass,
                        buy_passes: cfg.buy_robo_passes,
                        preset: HivePreset::from_str(&cfg.preset),
                        favorites: crate::rbc::FavoriteFields::from_config(&cfg),
                        aim_round: cfg.aim_round(),
                        drive: DriveToBuy::from_str(&cfg.drive_to_buy),
                        hive_slot: slot,
                        movespeed: speed,
                        hasty_bee_included: cfg.hasty_bee_included,
                        gumdrops_slot: cfg.gumdrops_slot.clamp(1, 7),
                        kill_mobs_before_run: cfg.kill_mobs_before_run,
                        reroll_r10_red: cfg.reroll_r10_red,
                        use_r10_stingers: cfg.use_r10_stingers,
                        stingers_slot: cfg.stingers_slot.clamp(1, 7),
                        r10_combat_overlay: cfg.r10_combat_overlay,
                        resume_round,
                        wait_between_rounds: cfg.wait_between_rounds.min(60),
                        quest_priorities: cfg.quest_priorities.clone(),
                        bee_priorities: cfg.bee_priorities.clone(),
                        upgrade_rules: cfg.upgrade_rules.clone(),
                    };
                    let mut watch = CogmowerWatch::new(detector.clone(), log.clone());
                    watch.cactus_capture = Some(crate::reports::local_cactus_capture(
                        gate.cactus_local.clone(),
                        log.clone(),
                    ));
                    let death_events = tx.clone();
                    crate::monitor::guarded_with_death(
                        &rbx,
                        &log,
                        &move |reason, image| {
                            let _ = death_events.send(EngineCommand::Event(
                                RunEvent::UnexpectedDeath { reason, image },
                            ));
                        },
                        || run_rbc_challenge(&ocr, &rbx, &mut watch, &settings, &log, start),
                    )?
                };
                let lost = input::DISCONNECTED.swap(false, Ordering::AcqRel);
                let died = input::DIED.swap(false, Ordering::AcqRel);
                if input::stop_requested() {
                    return Ok(false);
                }
                if !lost && died {
                    log("INFO", "Respawning and returning to the route.".into());
                    input::hyper_sleep(4200);
                    input::tap_key_times(input::Key::O, 8, 25, 30);
                    continue;
                }
                if !lost && ok {
                    return Ok(true);
                }
                policy.reset_after_healthy_run(started.elapsed());
                let decision = if lost {
                    policy.record_disconnect(active.load(Ordering::Acquire))
                } else {
                    policy.record_failure(true)
                };
                match decision {
                    RejoinDecision::Retry => {
                        log(
                            "WARN",
                            format!(
                                "Failure detected ({}/{}). Retrying...",
                                policy.failures, FAILURES_BEFORE_REJOIN
                            ),
                        );
                        input::release_all_keys();
                        input::left_button(false);
                        input::hyper_sleep(1500);
                        if input::stop_requested() {
                            return Ok(false);
                        }
                    }
                    RejoinDecision::Rejoin {
                        reconnect,
                        delay_ms,
                    } => {
                        let reason = if lost {
                            "Roblox disconnected."
                        } else {
                            "5 consecutive failures reached."
                        };
                        if !handle_rejoin(&tx, &log, reason, reconnect, delay_ms) {
                            return Ok(false);
                        }
                    }
                }
            }
        };
        let ok = match run() {
            Ok(ok) => ok,
            Err(e) => {
                if !input::stop_requested() {
                    log("ERROR", e);
                }
                false
            }
        };
        let _ = tx.send(EngineCommand::CycleDone { ok });
    });
}

fn engine_loop(
    rx: Receiver<EngineCommand>,
    tx: Sender<EngineCommand>,
    proxy: EventLoopProxy<HostEvent>,
    bindings: Arc<Mutex<Bindings>>,
) {
    use EngineCommand::*;
    use MacroStatus::*;
    let mut cfg = load_config();
    let planters = Arc::new(Mutex::new(crate::planters::config::load_planters()));
    let ai_detector = YoloDetector::load_default()
        .map(|d| Arc::new(Mutex::new(d)))
        .ok();
    let aerial_detector = ai_detector
        .as_ref()
        .and_then(|_| YoloDetector::load_aerial().ok())
        .map(|d| Arc::new(Mutex::new(d)));
    cfg.apply_capabilities(ai_detector.is_some());
    let gate = CaptureFlags {
        cactus_local: Arc::new(AtomicBool::new(cfg.save_roof_screenshots)),
        rewards: Arc::new(AtomicBool::new(false)),
    };
    let log_proxy = proxy.clone();
    let log: LogFn = Arc::new(move |level, msg| emit_log(&log_proxy, level, msg));
    let mut reports = Reports::new(log.clone());
    reports.discord = crate::reports::Discord::load();
    reports.meta = RunMeta {
        preset: cfg.preset.clone(),
        label: cfg.alt_name.clone(),
        role: String::new(),
        aim: cfg.aim_round(),
    };
    set_live_quest_enabled(reports.discord.wants_live_quest());
    gate.rewards
        .store(reports.discord.wants_rewards(), Ordering::Release);
    let link = crate::alts::spawn(tx.clone(), &cfg);
    let remote = |action: &str| {
        let _ = link.send(json!({"action":action}));
    };
    let mut stats = Totals::load();
    let mut baseline = stats.clone().unwrap_or_default();
    let mut hourly = Instant::now();
    let mut status = Idle;
    let mut busy = false;
    let mut testing_drives = false;
    let mut active_alt = None;
    let mut phase = Activity::Idle;
    let mut main_fields = Vec::new();
    let mut goo_field = None;
    let mut manual_alts = false;
    let mut reported = Activity::Idle;
    let mut local_stop = false;
    let mut pending = None;
    let mut role = String::new();
    let mut run = RunReport::default();
    let mut aim = 1;
    let ocr = WinOcr::new().map_err(|e| log("ERROR", e)).ok();
    let mut ai_overlay: Option<(OcrTestTarget, crate::overlay::OverlayHandle)> = None;
    let stop = || {
        input::set_stop_requested(true);
        input::set_paused(false);
        input::release_all_keys();
        input::left_button(false);
    };
    loop {
        if hourly.elapsed() >= Duration::from_secs(3600) {
            if let Ok(t) = stats.as_ref() {
                let delta = t.since_counts(baseline);
                reports.send_hourly_drives(delta);
                baseline = *t;
            }
            hourly = Instant::now();
        }
        let received = rx.recv_timeout(Duration::from_secs(1));
        let cmd = match received {
            Ok(ApplyPending) => match pending.take() {
                Some((field, paused)) if !busy => Follow(Some(field), paused),
                _ => continue,
            },
            Ok(c) => c,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        };
        let old = status;
        match cmd {
            Ready => {
                emit_status(&proxy, status);
                remote("refresh");
                if let Ok(p) = planters.lock() {
                    let _ = proxy.send_event(HostEvent::PlantersLoaded { state: p.clone() });
                }
                let _ = proxy.send_event(HostEvent::DiscordLoaded {
                    config: reports.discord.clone(),
                });
                let _ = proxy.send_event(HostEvent::ConfigLoaded {
                    config: cfg.clone(),
                    ground: ai_detector.is_some(),
                    aerial: aerial_detector.is_some(),
                });
                match &stats {
                    Ok(t) => {
                        let _ = proxy.send_event(HostEvent::Statistics { stats: *t });
                    }
                    Err(e) => log(
                        "ERROR",
                        format!("Cannot load drives.json. File preserved: {e}"),
                    ),
                }
            }
            Link(mut msg) => {
                if matches!(msg["action"].as_str(), Some("connect" | "discover")) {
                    if busy
                        && (active_alt.is_some()
                            || msg["action"] == "discover"
                            || !msg["key"].as_str().unwrap_or("").is_empty())
                    {
                        log(
                            "WARN",
                            "Stop the current run before pairing as an alt.".into(),
                        );
                        remote("refresh");
                        continue;
                    }
                    local_stop = false;
                    phase = Activity::Idle;
                    msg["preset"] = json!(cfg.preset);
                }
                match msg["action"].as_str() {
                    Some("start") => manual_alts = true,
                    Some("stop" | "connect" | "discover" | "disconnect") => manual_alts = false,
                    _ => {}
                }
                let _ = link.send(msg);
            }
            Links(state) => {
                let previous_role = role;
                role = state["role"].as_str().unwrap_or("off").to_owned();
                reports.meta.role = role.clone();
                if role == "main"
                    && previous_role != "main"
                    && active_alt.is_none()
                    && status != Idle
                {
                    let _ = link
                        .send(json!({"action":"fields","fields":main_fields,"round":run.round}));
                    let _ = link.send(json!({"action":"gooField","field":goo_field}));
                    remote("start");
                    if status == Paused {
                        remote("suspend");
                    }
                }
                let _ = proxy.send_event(HostEvent::AltState { state });
            }
            Discord(d) => {
                if let Some(id) = d.test_id {
                    let meta = reports.meta.clone();
                    let reply = proxy.clone();
                    thread::spawn(move || {
                        let (ok, message) = match d.test_delivery(&meta) {
                            Ok(()) => (true, "Discord test delivered.".to_string()),
                            Err(e) => (false, format!("Discord test failed: {e}.")),
                        };
                        emit_log(&reply, if ok { "SUCCESS" } else { "WARN" }, &message);
                        let _ = reply.send_event(HostEvent::DiscordResult { id, ok, message });
                    });
                } else if let Some(id) = d.preview_all_id {
                    let meta = reports.meta.clone();
                    let reply = proxy.clone();
                    let logger = log.clone();
                    thread::spawn(move || {
                        let (ok, message) = match d.send_all_previews(&meta, &logger) {
                            Ok(count) => (true, format!("Sent {count} Discord preview embeds.")),
                            Err(e) => (false, format!("Preview failed: {e}.")),
                        };
                        emit_log(&reply, if ok { "SUCCESS" } else { "WARN" }, &message);
                        let _ = reply.send_event(HostEvent::DiscordResult { id, ok, message });
                    });
                } else {
                    gate.rewards.store(d.wants_rewards(), Ordering::Release);
                    set_live_quest_enabled(d.wants_live_quest());
                    if !d.wants_rewards() || !d.same_destination(&reports.discord) {
                        run.image = None;
                    }
                    if let Err(e) = d.save() {
                        log("WARN", format!("Could not save webhook settings: {e}"));
                    }
                    reports.discord = d;
                }
            }
            ApplyPending => unreachable!(),
            AltGathering => {
                if active_alt.is_some() {
                    phase = Activity::Gathering;
                }
            }
            Follow(field, paused) => {
                if field.is_some() && local_stop {
                    continue;
                }
                if !busy {
                    pending = None;
                }
                if field.is_none() {
                    pending = None;
                    phase = Activity::Idle;
                }
                if active_alt.is_some() {
                    if field != active_alt || input::stop_requested() {
                        pending = field.map(|f| (f, paused));
                        stop();
                        status = Idle;
                    } else {
                        input::set_paused(paused);
                        status = if paused { Paused } else { Running };
                    }
                } else if !busy && !paused {
                    if let Some(f) = field {
                        active_alt = Some(f);
                        phase = Activity::Joining;
                        busy = true;
                        status = Running;
                        input::set_stop_requested(false);
                        spawn_run(
                            cfg.clone(),
                            ai_detector.clone(),
                            Arc::clone(&planters),
                            tx.clone(),
                            log.clone(),
                            Some(f),
                            false,
                            gate.clone(),
                        );
                    }
                }
            }
            Start(reset_first) if status == Idle => {
                if busy {
                    log("WARN", "Previous run is still stopping.".into());
                    continue;
                }
                if role == "alt" || role == "connecting" || role == "requesting" {
                    log("WARN", "Use Start Alts in the main session.".into());
                    continue;
                }
                if ocr.is_none() {
                    log("ERROR", "OCR unavailable.".into());
                    reports.send_error("OCR unavailable.");
                    continue;
                }
                if let Some((_, mut handle)) = ai_overlay.take() {
                    handle.stop();
                }
                input::set_stop_requested(false);
                input::set_paused(false);
                busy = true;
                status = Running;
                run = RunReport::default();
                aim = cfg.aim_round();
                reports.meta.preset = cfg.preset.clone();
                reports.meta.label = cfg.alt_name.clone();
                reports.meta.aim = aim;
                reports.send_process(ProcessState::Started);
                remote("start");
                spawn_run(
                    cfg.clone(),
                    ai_detector.clone(),
                    Arc::clone(&planters),
                    tx.clone(),
                    log.clone(),
                    None,
                    reset_first,
                    gate.clone(),
                );
            }
            Start(_) | Pause => {
                if status == Idle || (matches!(cmd, Start(_)) && status == Running) {
                    continue;
                }
                input::CLOSE_ON_RESUME.store(
                    status == Paused && matches!(cmd, Start(true)),
                    Ordering::Release,
                );
                status = if status == Paused { Running } else { Paused };
                input::set_paused(status == Paused);
                if status == Paused {
                    run.paused = true;
                    run.active_status = "Paused".into();
                    reports.send_process(ProcessState::Paused);
                    reports.update_live_card(&run, true);
                } else {
                    run.paused = false;
                    run.active_status = if run.round > 0 {
                        format!("Round {} resumed", run.round)
                    } else {
                        "Resumed".into()
                    };
                    reports.send_process(ProcessState::Resumed);
                    reports.update_live_card(&run, true);
                }
                if active_alt.is_none() {
                    remote(if status == Paused {
                        "suspend"
                    } else {
                        "resume"
                    });
                }
            }
            Stop if testing_drives => {
                input::set_stop_requested(true);
            }
            Stop => {
                pending = None;
                manual_alts = false;
                if active_alt.is_some()
                    || role == "alt"
                    || role == "connecting"
                    || role == "requesting"
                {
                    local_stop = true;
                    remote("disconnect");
                } else {
                    remote("stop");
                }
                if busy {
                    stop();
                    status = Idle;
                    run.paused = false;
                    reports.send_process(ProcessState::Stopped);
                    log("WARN", "Stop requested.".into());
                }
            }
            CycleDone { ok } => {
                busy = false;
                status = Idle;
                let stopped = input::stop_requested();
                if active_alt.take().is_none() {
                    if !manual_alts {
                        remote("stop");
                    }
                    main_fields.clear();
                    goo_field = None;
                    remote("fields");
                    if !ok && !stopped {
                        reports.send_error("Main macro ended early. Check the desktop logs.");
                        if run.round > run.completed && run.failed_round_reported != Some(run.round)
                        {
                            reports.send_round_failed(run.round, "Run ended early.");
                        }
                    }
                    let (reason, outcome) = if stopped {
                        ("Stopped manually.", "stopped")
                    } else if ok {
                        ("Challenge finished.", "won")
                    } else {
                        ("Challenge ended early.", "failed")
                    };
                    log(
                        if outcome == "failed" {
                            "WARN"
                        } else {
                            "SUCCESS"
                        },
                        reason.into(),
                    );
                    reports.summary(&mut run, reason, outcome);
                } else {
                    phase = if stopped || ok {
                        Activity::Idle
                    } else {
                        Activity::Failed
                    };
                    if pending.is_some() {
                        let _ = tx.send(ApplyPending);
                    }
                }
                log(
                    if stopped || ok { "INFO" } else { "WARN" },
                    if stopped {
                        "Run stopped."
                    } else if ok {
                        "Run complete."
                    } else {
                        "Run ended early."
                    }
                    .into(),
                );
            }
            Event(e) => match e {
                RunEvent::Hive(slot) => {
                    if active_alt.is_some() {
                        phase = Activity::Traveling;
                    }
                    cfg.hive_slot = slot.to_string();
                    if let Err(e) = save_config(&cfg) {
                        log("ERROR", e);
                    }
                    let _ = proxy.send_event(HostEvent::HiveClaimed { slot });
                }
                RunEvent::Fields(fields) => {
                    if let Ok(mut p) = planters.lock() {
                        p.live_field = fields
                            .first()
                            .copied()
                            .map(crate::planters::data::PlanterField::from_field_id);
                    }
                    main_fields = fields;
                    if main_fields.is_empty() {
                        goo_field = None;
                        run.active_field = None;
                    } else {
                        run.active_field = Some(
                            main_fields
                                .iter()
                                .map(|f| f.display_name())
                                .collect::<Vec<_>>()
                                .join(", "),
                        );
                        reports.update_live_card(&run, false);
                    }
                    let _ = link
                        .send(json!({"action":"fields","fields":main_fields,"round":run.round}));
                }
                RunEvent::GooField(field) => {
                    if field.is_some() {
                        if let Some(quest) =
                            run.active_quest.as_mut().filter(|q| !q.ends_with(" · Goo"))
                        {
                            quest.push_str(" · Goo");
                            reports.send_goo_detected(run.round);
                            reports.update_live_card(&run, true);
                        }
                    }
                    goo_field = field;
                    let _ = link.send(json!({"action":"gooField","field":field}));
                }
                RunEvent::Drive(d) => {
                    run.drives.increment(d);
                    reports.update_live_card(&run, false);
                    if let Ok(t) = stats.as_mut() {
                        if let Err(e) = t.record(d) {
                            log("ERROR", format!("Drive totals not saved: {e}"));
                        }
                        let _ = proxy.send_event(HostEvent::Statistics { stats: *t });
                    }
                }
                RunEvent::Round {
                    round: n,
                    aim: target,
                } => {
                    aim = target;
                    reports.meta.aim = target;
                    if n == 1 || !run.active() {
                        reports.summary(&mut run, "Challenge interrupted.", "stopped");
                        run.start(aim);
                        let _ = proxy.send_event(HostEvent::RoundProgress { round: 0, aim });
                    }
                    run.mark_round(n);
                    reports.update_live_card(&run, true);
                }
                RunEvent::Complete(n) => {
                    let (round_secs, elapsed) = run.mark_complete(n);
                    let _ = proxy.send_event(HostEvent::RoundProgress { round: n, aim });
                    reports.send_round_complete(n, aim, round_secs, elapsed);
                    reports.update_live_card(&run, true);
                }
                RunEvent::Cogs(n) => {
                    let prev = run.mark_cogs(n);
                    reports.send_cogs(run.round, n, prev);
                    reports.update_live_card(&run, false);
                }
                RunEvent::Pathing(dest) => {
                    run.active_status = dest.clone();
                    reports.send_pathing(run.round, dest);
                    reports.update_live_card(&run, false);
                }
                RunEvent::QuestDetected {
                    round,
                    quest_a,
                    quest_b,
                    rating_a,
                    rating_b,
                    picked,
                    has_goo,
                    chosen,
                } => {
                    let picked_rating = if picked == 2 { rating_b } else { rating_a };
                    run.active_quest = Some(if has_goo {
                        format!("{chosen} ({picked_rating:.2}) · Goo")
                    } else {
                        format!("{chosen} ({picked_rating:.2})")
                    });
                    reports.send_quest(
                        round, &quest_a, &quest_b, rating_a, rating_b, picked, has_goo, &chosen,
                    );
                    reports.update_live_card(&run, true);
                }
                RunEvent::DigitalBeeFound(round) => {
                    run.active_status = format!("Digital Bee found on round {round}");
                    let drive = DriveToBuy::from_str(&cfg.drive_to_buy);
                    reports.send_digital_bee(round, drive);
                    reports.update_live_card(&run, true);
                }
                RunEvent::DrivesStarted { round, drive } => {
                    let r = if round > 0 { round } else { run.round };
                    run.active_status = format!("Running {drive:?} Drives");
                    reports.send_drives_started(r, drive);
                    reports.update_live_card(&run, true);
                }
                RunEvent::RbcFailed { round, reason } => {
                    run.failed_round_reported = Some(round);
                    run.failed_reason = Some(reason.clone());
                    run.active_status = format!("Round {round} failed");
                    reports.send_round_failed(round, reason);
                    reports.update_live_card(&run, true);
                }
                RunEvent::UnexpectedDeath { reason, image } => {
                    run.active_status = reason.clone();
                    reports.send_death(run.round, reason, image);
                    reports.update_live_card(&run, false);
                }
                RunEvent::RoboPass(msg) => {
                    run.active_status = msg.clone();
                    reports.send_robo_pass(msg);
                    reports.update_live_card(&run, false);
                }
                RunEvent::Rewards(frame) => {
                    if reports.discord.wants_rewards() && run.image.is_none() {
                        run.image = Some(frame);
                    }
                }
                RunEvent::PlantersSync => {
                    if let Ok(p) = planters.lock() {
                        let _ = proxy.send_event(HostEvent::PlantersLoaded { state: p.clone() });
                    }
                }
                RunEvent::Summary(reason) => {
                    let outcome = if reason.contains("finished") {
                        "won"
                    } else if reason.contains("Stopped") || reason.contains("Quit") {
                        "stopped"
                    } else {
                        "failed"
                    };
                    log(
                        if outcome == "failed" {
                            "WARN"
                        } else {
                            "SUCCESS"
                        },
                        reason.into(),
                    );
                    reports.summary(&mut run, reason, outcome);
                }
                RunEvent::Disconnected => {
                    run.active_status = "Disconnected — reconnecting…".into();
                    reports.send_disconnected(run.round);
                    reports.update_live_card(&run, true);
                }
            },
            UpdateConfig(mut next) => {
                next.apply_capabilities(ai_detector.is_some());
                if next.gumdrops_slot != cfg.gumdrops_slot {
                    let _ = link.send(json!({"action":"localSlot","slot":next.gumdrops_slot}));
                }
                if next.sync_alt_gumdrops != cfg.sync_alt_gumdrops {
                    let _ = link
                        .send(json!({"action":"syncGumdrops","enabled":next.sync_alt_gumdrops}));
                }
                if next.preset != cfg.preset {
                    let _ = link.send(json!({"action":"preset","preset":next.preset}));
                }
                cfg = next;
                reports.meta.preset = cfg.preset.clone();
                reports.meta.label = cfg.alt_name.clone();
                reports.meta.aim = cfg.aim_round();
                gate.cactus_local
                    .store(cfg.save_roof_screenshots, Ordering::Release);
                if let Ok(mut b) = bindings.lock() {
                    *b = Bindings::from_config(&cfg);
                }
                if let Err(e) = save_config(&cfg) {
                    log("ERROR", e);
                }
            }
            UpdatePlanters(next) => {
                if let Ok(mut p) = planters.lock() {
                    p.apply_settings_from(next);
                    if let Err(e) = crate::planters::config::save_planters(&p) {
                        log("ERROR", e);
                    }
                }
            }
            PlantersAction(msg) => {
                if msg.get("action").and_then(|v| v.as_str()) == Some("syncOnly") {
                    if let Ok(p) = planters.lock() {
                        let _ = proxy.send_event(HostEvent::PlantersLoaded { state: p.clone() });
                    }
                } else {
                    if let Err(e) = crate::planters::apply_action(&planters, &msg, &log) {
                        log("WARN", e);
                    }
                    if let Ok(p) = planters.lock() {
                        let _ = proxy.send_event(HostEvent::PlantersLoaded { state: p.clone() });
                    }
                }
            }
            ReadNectars => {
                let Some(rbx) = find_roblox_window() else {
                    log(
                        "WARN",
                        "Roblox window not found. Open Bee Swarm Simulator first.".into(),
                    );
                    continue;
                };
                match crate::planters::vision::read_nectar_levels(&rbx) {
                    Ok(levels) => {
                        let summary = levels
                            .iter()
                            .map(|(n, v)| format!("{} {:.0}%", n.display_name(), v))
                            .collect::<Vec<_>>()
                            .join(" · ");
                        if let Ok(mut p) = planters.lock() {
                            p.nectar_levels = levels;
                            let _ = crate::planters::config::save_planters(&p);
                            let _ =
                                proxy.send_event(HostEvent::PlantersLoaded { state: p.clone() });
                        }
                        log("SUCCESS", format!("Nectars: {summary}"));
                    }
                    Err(e) => log("WARN", format!("Could not read nectar bars: {e}")),
                }
            }
            TestDrive(request) => {
                if busy || status != Idle {
                    let _ = proxy.send_event(HostEvent::DriveTestResult {
                        ok: false,
                        message: "Stop the macro or wait for the current test to finish.".into(),
                    });
                    continue;
                }
                busy = true;
                testing_drives = true;
                input::set_stop_requested(false);
                input::set_paused(false);
                let reply = tx.clone();
                thread::spawn(move || {
                    let result = std::panic::catch_unwind(|| drive_tests::run(request))
                        .unwrap_or_else(|_| {
                            Err("Drive test interrupted. Check Roblox before retrying.".into())
                        });
                    let _ = reply.send(EngineCommand::DriveTestDone(result));
                });
            }
            DriveTestDone(result) => {
                testing_drives = false;
                busy = false;
                let ok = result.is_ok();
                let message = result.unwrap_or_else(|reason| reason);
                log(
                    if ok { "SUCCESS" } else { "WARN" },
                    format!("Drive test: {message}"),
                );
                let _ = proxy.send_event(HostEvent::DriveTestResult { ok, message });
            }
            TestOcr(target) => {
                if target == OcrTestTarget::SprinklerPixel {
                    if busy {
                        emit_ocr_result(
                            &proxy,
                            target,
                            false,
                            "Stop the current run before testing sprinkler alignment.".into(),
                            String::new(),
                        );
                        continue;
                    }
                    if let Some((_, mut handle)) = ai_overlay.take() {
                        handle.stop();
                    }
                    let Some(_) = find_roblox_window() else {
                        emit_ocr_result(
                            &proxy,
                            target,
                            false,
                            "Roblox window not found. Open Bee Swarm Simulator first.".into(),
                            String::new(),
                        );
                        continue;
                    };
                    let speed = cfg
                        .move_speed
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|v| *v > 0.0 && *v <= 100.0)
                        .unwrap_or(29.0);
                    let test_log = log.clone();
                    let test_proxy = proxy.clone();
                    emit_ocr_result(
                        &proxy,
                        target,
                        true,
                        "Focusing Roblox and aligning to planted sprinkler by color (no AI, F3 to stop).".into(),
                        String::new(),
                    );
                    thread::spawn(move || {
                        let _overlay = crate::overlay::spawn_sprinkler_overlay(test_log.clone());
                        match crate::robo_cycle::gathering::test_sprinkler_align(speed, &test_log) {
                            Ok((summary, raw)) => {
                                let ok = summary.starts_with("Aligned");
                                input::hyper_sleep(800);
                                emit_ocr_result(&test_proxy, target, ok, summary, raw);
                            }
                            Err(err) => {
                                emit_ocr_result(&test_proxy, target, false, err, String::new());
                            }
                        }
                    });
                    continue;
                }
                if target == OcrTestTarget::HasteOverlay {
                    if let Some((active_target, mut handle)) = ai_overlay.take() {
                        handle.stop();
                        if active_target == target {
                            let _ = proxy.send_event(HostEvent::OcrResult {
                                target: target.label().to_string(),
                                ok: true,
                                summary: "Live Haste overlay closed.".into(),
                                raw_text: String::new(),
                            });
                            continue;
                        }
                    }
                    let base = cfg
                        .move_speed
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|v| *v > 0.0 && *v <= 100.0)
                        .unwrap_or(29.0);
                    let sample = Arc::new(move |rbx: &RobloxWindow| {
                        let i = input::hud::inspect_live_speed(rbx, base);
                        (
                            i.speed,
                            i.haste,
                            i.coconut,
                            i.haste_plus,
                            i.toxin,
                            i.bear_morph,
                        )
                    });
                    let handle = crate::overlay::spawn_haste_overlay(base, sample, log.clone());
                    ai_overlay = Some((target, handle));
                    let _ = proxy.send_event(HostEvent::OcrResult {
                        target: target.label().to_string(),
                        ok: true,
                        summary: "Live Haste overlay started (click again to close).".into(),
                        raw_text: String::new(),
                    });
                    continue;
                }
                if matches!(target, OcrTestTarget::SmileyStand) {
                    if busy {
                        emit_ocr_result(
                            &proxy,
                            target,
                            false,
                            "Stop the current run before testing Smiley stand.".into(),
                            String::new(),
                        );
                        continue;
                    }
                    let Some(det) = ai_detector.as_ref().map(Arc::clone) else {
                        emit_ocr_result(
                            &proxy,
                            target,
                            false,
                            "AI detector unavailable.".into(),
                            String::new(),
                        );
                        continue;
                    };
                    let test_log = log.clone();
                    let test_proxy = proxy.clone();
                    emit_ocr_result(
                        &proxy,
                        target,
                        true,
                        "Running Smiley test (stand 2.15s → next). Press F3 to stop.".into(),
                        String::new(),
                    );
                    thread::spawn(move || {
                        match crate::robo_cycle::gathering::test_smiley_stand(&det, &test_log) {
                            Ok((summary, raw)) => {
                                emit_ocr_result(&test_proxy, target, true, summary, raw);
                            }
                            Err(err) => {
                                emit_ocr_result(&test_proxy, target, false, err, String::new());
                            }
                        }
                    });
                    continue;
                }
                if matches!(target, OcrTestTarget::TargetOverlay) {
                    let active_same = ai_overlay
                        .as_ref()
                        .is_some_and(|(kind, h)| *kind == target && h.is_running());
                    if let Some((_, mut handle)) = ai_overlay.take() {
                        handle.stop();
                    }
                    if active_same {
                        emit_ocr_result(
                            &proxy,
                            target,
                            true,
                            "Live Target Template overlay stopped.".into(),
                            String::new(),
                        );
                        continue;
                    }
                    ai_overlay = Some((target, crate::overlay::spawn_target_overlay()));
                    emit_ocr_result(
                        &proxy,
                        target,
                        true,
                        "Live Target Template overlay started. Click Target Overlay again to close it.".into(),
                        String::new(),
                    );
                    continue;
                }
                if matches!(target, OcrTestTarget::TargetChase) {
                    if busy {
                        emit_ocr_result(
                            &proxy,
                            target,
                            false,
                            "Stop the current run before testing target chase.".into(),
                            String::new(),
                        );
                        continue;
                    }
                    let test_log = log.clone();
                    let test_proxy = proxy.clone();
                    emit_ocr_result(
                        &proxy,
                        target,
                        true,
                        "Running target chase test (template match, 2× Orange → Neon). Press F3 to stop.".into(),
                        String::new(),
                    );
                    thread::spawn(move || {
                        match crate::robo_cycle::gathering::test_target_chase(&test_log) {
                            Ok((summary, raw)) => {
                                emit_ocr_result(&test_proxy, target, true, summary, raw);
                            }
                            Err(err) => {
                                emit_ocr_result(&test_proxy, target, false, err, String::new());
                            }
                        }
                    });
                    continue;
                }
                if matches!(target, OcrTestTarget::AerialModel) {
                    let active_same = ai_overlay
                        .as_ref()
                        .is_some_and(|(kind, h)| *kind == target && h.is_running());
                    if let Some((_, mut handle)) = ai_overlay.take() {
                        handle.stop();
                    }
                    if active_same {
                        emit_ocr_result(
                            &proxy,
                            target,
                            true,
                            "Live aerial AI overlay stopped.".into(),
                            String::new(),
                        );
                        continue;
                    }
                    if busy {
                        emit_ocr_result(
                            &proxy,
                            target,
                            false,
                            "Stop the current run before testing the aerial model.".into(),
                            String::new(),
                        );
                        continue;
                    }
                    let Some(det) = aerial_detector.as_ref().map(Arc::clone) else {
                        emit_ocr_result(
                            &proxy,
                            target,
                            false,
                            "Aerial AI detector unavailable.".into(),
                            String::new(),
                        );
                        continue;
                    };
                    ai_overlay = Some((
                        target,
                        crate::overlay::spawn_overlay(det, crate::cactus_scan::DEFAULT_AERIAL_CONF),
                    ));
                    emit_ocr_result(
                        &proxy,
                        target,
                        true,
                        "Live aerial AI overlay started. Click Test Aerial Model again to close it.".into(),
                        String::new(),
                    );
                    continue;
                }
                if matches!(target, OcrTestTarget::AiModel) {
                    let active_same = ai_overlay
                        .as_ref()
                        .is_some_and(|(kind, h)| *kind == target && h.is_running());
                    if let Some((_, mut handle)) = ai_overlay.take() {
                        handle.stop();
                    }
                    if active_same {
                        emit_ocr_result(
                            &proxy,
                            target,
                            true,
                            "Live AI detection overlay stopped.".into(),
                            String::new(),
                        );
                        continue;
                    }
                    let Some(det) = ai_detector.as_ref() else {
                        emit_ocr_result(
                            &proxy,
                            target,
                            false,
                            "AI detector unavailable.".into(),
                            String::new(),
                        );
                        continue;
                    };
                    ai_overlay = Some((
                        target,
                        crate::overlay::spawn_overlay(
                            Arc::clone(det),
                            crate::overlay::DEFAULT_CONFIDENCE,
                        ),
                    ));
                    log(
                        "INFO",
                        format!(
                            "Live AI overlay started ({}). Click Test Detection (Overlay) again to close it.",
                            crate::overlay::OVERLAY_TITLE
                        ),
                    );
                }
                run_ocr_diagnostic(&ocr, &ai_detector, &cfg, target, &proxy);
            }
        }
        let activity = match (active_alt, status) {
            (Some(_), Paused) => Activity::Paused,
            (Some(_), Idle) => Activity::Stopping,
            _ => phase,
        };
        if activity != reported {
            reported = activity;
            let _ = link.send(json!({"action":"activity","value":activity}));
        }
        if old != status {
            let message = match status {
                Running if old == Paused => "Macro resumed.",
                Running => "Macro started.",
                Paused => "Macro paused.",
                Idle => "Macro idle.",
            };
            log("INFO", message.into());
            emit_status(&proxy, status);
        }
    }
}

fn emit_ocr_result(
    proxy: &EventLoopProxy<HostEvent>,
    target: OcrTestTarget,
    ok: bool,
    summary: String,
    raw_text: String,
) {
    emit_log(
        proxy,
        if ok { "SUCCESS" } else { "WARN" },
        format!("OCR [{}]: {}", target.label(), summary),
    );
    let _ = proxy.send_event(HostEvent::OcrResult {
        target: target.label().to_string(),
        ok,
        summary,
        raw_text,
    });
}

fn run_ocr_diagnostic(
    ocr: &Option<WinOcr>,
    ai_detector: &Option<Arc<Mutex<YoloDetector>>>,
    cfg: &MacroConfig,
    target: OcrTestTarget,
    proxy: &EventLoopProxy<HostEvent>,
) {
    let Some(rbx) = find_roblox_window() else {
        emit_ocr_result(
            proxy,
            target,
            false,
            "Roblox window not found. Open Bee Swarm Simulator first.".into(),
            String::new(),
        );
        return;
    };

    if matches!(target, OcrTestTarget::AiModel | OcrTestTarget::AerialModel) {
        let Some(det) = ai_detector.as_ref() else {
            emit_ocr_result(
                proxy,
                target,
                false,
                format!("Detector not loaded ({}).", target.label()),
                String::new(),
            );
            return;
        };
        let frame = capture_window_client(rbx.hwnd, rbx.width, rbx.height)
            .or_else(|_| capture_client_region(rbx.hwnd, 0, 0, rbx.width, rbx.height));
        match frame.and_then(|img| {
            let dets = det.lock().map_err(|e| e.to_string())?.detect(
                &img.bgra,
                img.width,
                img.height,
                crate::overlay::DEFAULT_CONFIDENCE,
            )?;
            Ok(dets)
        }) {
            Ok(dets) => {
                let summary = format!(
                    "Overlay active with {} detection(s) on {}x{}. Click again to stop.",
                    dets.len(),
                    rbx.width,
                    rbx.height
                );
                let raw = dets
                    .iter()
                    .map(|d| {
                        format!(
                            "{} ({:.0}%) at x={} y={} {}x{}",
                            d.kind.label(),
                            d.confidence * 100.0,
                            d.x,
                            d.y,
                            d.width,
                            d.height
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                emit_ocr_result(proxy, target, true, summary, raw);
            }
            Err(err) => emit_ocr_result(proxy, target, false, err, String::new()),
        }
        return;
    }

    let Some(engine) = ocr.as_ref() else {
        emit_ocr_result(
            proxy,
            target,
            false,
            "Windows OCR engine is not available.".into(),
            String::new(),
        );
        return;
    };

    let preset = HivePreset::from_str(&cfg.preset);
    match target {
        OcrTestTarget::TopPrompt => match ocr_1080_region(engine, &rbx, 760, 0, 400, 125, 2) {
            Ok(res) => {
                let clean = res.text.trim().replace('\n', " | ");
                let frame = crate::paths::interaction_frame(&rbx);
                let summary = if frame {
                    format!(
                        "Interaction frame detected ({}x{}) {clean}",
                        rbx.width, rbx.height
                    )
                } else if clean.is_empty() {
                    format!("No prompt text seen ({}x{}).", rbx.width, rbx.height)
                } else {
                    format!("Detected: \"{clean}\" ({}x{})", rbx.width, rbx.height)
                };
                emit_ocr_result(proxy, target, frame || !clean.is_empty(), summary, res.text);
            }
            Err(err) => emit_ocr_result(proxy, target, false, err, String::new()),
        },
        OcrTestTarget::Quests => {
            match read_and_evaluate_quests(engine, &rbx, preset, 1, 30, &cfg.quest_priorities) {
                Ok(choice) => {
                    let summary = format!(
                        "A: '{}' ({:.1}) | B: '{}' ({:.1}) -> Pick Quest {}",
                        choice.quest_a.label,
                        choice.quest_a.rating,
                        choice.quest_b.label,
                        choice.quest_b.rating,
                        choice.picked
                    );
                    emit_ocr_result(proxy, target, true, summary, choice.raw_text);
                }
                Err(err) => emit_ocr_result(proxy, target, false, err, String::new()),
            }
        }
        OcrTestTarget::Bees => {
            match inspect_bee_cards(engine, &rbx, preset, &cfg.bee_priorities, false) {
                Ok((best, raw)) => {
                    let summary = match best {
                        Some((key, weight, _, _)) => {
                            format!(
                                "Best bee for {:?}: '{}' (weight {:.0})",
                                preset, key, weight
                            )
                        }
                        None => "No known bee names matched in OCR.".to_string(),
                    };
                    emit_ocr_result(proxy, target, true, summary, raw);
                }
                Err(err) => emit_ocr_result(proxy, target, false, err, String::new()),
            }
        }
        OcrTestTarget::QuestComplete => {
            let status = check_quest_completion(engine, &rbx);
            let summary = if status.active {
                "Round active"
            } else if status.is_complete {
                "Completion prompt detected"
            } else {
                "Round status unknown"
            }
            .to_string();
            emit_ocr_result(proxy, target, true, summary, status.tracker_text);
        }
        OcrTestTarget::AiModel
        | OcrTestTarget::AerialModel
        | OcrTestTarget::TargetOverlay
        | OcrTestTarget::TargetChase
        | OcrTestTarget::SmileyStand
        | OcrTestTarget::HasteOverlay
        | OcrTestTarget::SprinklerPixel => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_quests_bypass_hive_and_preserve_the_slot_after_an_ocr_failure() {
        let mut policy = RejoinPolicy::default();
        let open = || StartPosition::Quests(Some(6));
        for n in 1..FAILURES_BEFORE_REJOIN {
            assert_eq!(policy.record_failure(true), RejoinDecision::Retry);
            assert_eq!(
                policy.challenge_start(open(), 4),
                Ok((4, ChallengeStart::Quests(6)))
            );
            assert_eq!(policy.failures, n);
        }
        assert!(matches!(
            policy.record_failure(true),
            RejoinDecision::Rejoin { reconnect: 1, .. }
        ));
        assert_eq!(policy.failures, 0);
        assert!(policy
            .challenge_start(StartPosition::Quests(None), 4)
            .is_err());
        assert_eq!(
            policy.challenge_start(StartPosition::Hive(2), 4),
            Ok((2, ChallengeStart::Hive))
        );
        assert_eq!(
            policy.challenge_start(open(), 2),
            Ok((2, ChallengeStart::Quests(6)))
        );
        policy.record_disconnect(true);
        assert!(policy.challenge_start(open(), 2).is_ok());
        assert!(!policy.recover_rewards);
    }

    #[test]
    fn rejoin_policy_rejoins_infinitely_after_five_failures_with_capped_backoff() {
        let mut policy = RejoinPolicy::default();
        for _ in 0..4 {
            assert_eq!(policy.record_failure(false), RejoinDecision::Retry);
        }
        assert_eq!(
            policy.record_failure(true),
            RejoinDecision::Rejoin {
                reconnect: 1,
                delay_ms: 1500
            }
        );
        assert!(policy.recover_rewards);
        assert_eq!(policy.failures, 0);

        assert_eq!(policy.record_failure(false), RejoinDecision::Retry);
        assert_eq!(
            policy.record_disconnect(true),
            RejoinDecision::Rejoin {
                reconnect: 2,
                delay_ms: 3000
            }
        );
        assert_eq!(policy.failures, 0);

        for (expected, delay) in [(3, 5000), (4, 10_000), (5, 15_000), (20, 15_000)] {
            policy.reconnects = expected - 1;
            assert_eq!(
                policy.record_disconnect(false),
                RejoinDecision::Rejoin {
                    reconnect: expected,
                    delay_ms: delay
                }
            );
        }

        policy.reset_after_healthy_run(Duration::from_secs(121));
        assert_eq!(policy.reconnects, 0);
        assert_eq!(policy.failures, 0);
    }
}
