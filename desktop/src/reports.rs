use crate::{cogmower_watch::LogFn, config::config_path, rbc::DriveToBuy, roblox::CapturedImage};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::HashMap,
    fs,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Condvar, LazyLock, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const LIVE_EDIT_INTERVAL: Duration = Duration::from_secs(1);
const URGENT_EDIT_INTERVAL: Duration = Duration::from_millis(350);
const QUEST_MAX_AGE: Duration = Duration::from_millis(1500);

static DISCORD_HTTP: LazyLock<ureq::Agent> = LazyLock::new(agent);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(15);
const MAX_EVENT_QUEUE: usize = 64;

static LIVE_QUEST_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_live_quest_enabled(enabled: bool) {
    LIVE_QUEST_ENABLED.store(enabled, Ordering::Release);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessState {
    Started,
    Paused,
    Resumed,
    Stopped,
}

#[derive(Debug, Clone, Default)]
pub struct RunMeta {
    pub preset: String,
    pub label: String,
    pub role: String,
    pub aim: u32,
}

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Totals {
    pub red: u64,
    pub blue: u64,
    pub white: u64,
    pub glitched: u64,
}

impl Totals {
    pub fn load() -> Result<Self, String> {
        match fs::read(config_path().with_file_name("drives.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn record(&mut self, drive: DriveToBuy) -> std::io::Result<()> {
        self.increment(drive);
        self.save(&config_path().with_file_name("drives.json"))
    }
    pub fn increment(&mut self, drive: DriveToBuy) {
        match drive {
            DriveToBuy::Red => self.red += 1,
            DriveToBuy::Blue => self.blue += 1,
            DriveToBuy::White => self.white += 1,
        }
    }
    fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        let temp = path.with_extension("tmp");
        fs::write(&temp, serde_json::to_vec(self)?)?;
        fs::rename(temp, path)
    }
    pub fn since_counts(self, start: Self) -> Totals {
        Totals {
            red: self.red.saturating_sub(start.red),
            blue: self.blue.saturating_sub(start.blue),
            white: self.white.saturating_sub(start.white),
            glitched: self.glitched.saturating_sub(start.glitched),
        }
    }
    pub fn total(self) -> u64 {
        self.red + self.blue + self.white + self.glitched
    }
    pub fn since(self, start: Self) -> String {
        let d = self.since_counts(start);
        format!(
            "Red {} · Blue {} · White {} · Glitched {}",
            d.red, d.blue, d.white, d.glitched
        )
    }
}

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(12)))
        .user_agent(concat!("RBC-Macro/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn time_prefix(unix: u64) -> String {
    format!("[<t:{unix}:T>]")
}

fn format_duration(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}h {m:02}m {s:02}s")
    } else {
        format!("{m}m {s:02}s")
    }
}

fn single_drive_color(counts: Totals) -> Option<(&'static str, &'static str, u64)> {
    let entries = [
        ("🔴", "Red", counts.red),
        ("⚪", "White", counts.white),
        ("🔵", "Blue", counts.blue),
        ("🟣", "Glitched", counts.glitched),
    ];
    let mut found = None;
    for item in entries {
        if item.2 > 0 {
            if found.is_some() {
                return None;
            }
            found = Some(item);
        }
    }
    found
}

fn format_drives(counts: Totals) -> String {
    if let Some((dot, name, n)) = single_drive_color(counts) {
        let noun = if n == 1 { "Drive" } else { "Drives" };
        return format!("{dot} **{n}** {name} {noun}");
    }
    let mut parts = Vec::new();
    if counts.red > 0 {
        parts.push(format!("🔴 {}", counts.red));
    }
    if counts.white > 0 {
        parts.push(format!("⚪ {}", counts.white));
    }
    if counts.blue > 0 {
        parts.push(format!("🔵 {}", counts.blue));
    }
    if counts.glitched > 0 {
        parts.push(format!("🟣 {}", counts.glitched));
    }
    if parts.is_empty() {
        "**0** Drives".to_owned()
    } else {
        format!("**{}** Drives ({})", counts.total(), parts.join(" · "))
    }
}

fn default_ping(event: &str) -> bool {
    matches!(
        event,
        "errors" | "disconnects" | "roundFails" | "unexpectedDeaths"
    )
}

fn truncate_chars(text: String, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text
    } else {
        text.chars().take(max_chars).collect()
    }
}

#[derive(Debug)]
enum DeliveryError {
    RateLimited(Duration),
    Failed(String),
}

fn parse_retry_after(header: Option<&str>, body: &str) -> Duration {
    if let Some(raw) = header.and_then(|s| s.trim().parse::<f64>().ok()) {
        if raw.is_finite() && raw > 0.0 {
            return Duration::from_secs_f64(raw).clamp(Duration::from_millis(250), MAX_RETRY_AFTER);
        }
    }
    if let Ok(json_body) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(raw) = json_body.get("retry_after").and_then(|v| v.as_f64()) {
            if raw.is_finite() && raw > 0.0 {
                return Duration::from_secs_f64(raw)
                    .clamp(Duration::from_millis(250), MAX_RETRY_AFTER);
            }
        }
    }
    Duration::from_secs(2)
}

fn parse_webhook_base(raw: &str) -> Result<&str, &'static str> {
    let trimmed = raw.trim().trim_end_matches('/');
    let rest = [
        "https://discord.com/api/webhooks/",
        "https://ptb.discord.com/api/webhooks/",
        "https://canary.discord.com/api/webhooks/",
    ]
    .iter()
    .find_map(|prefix| trimmed.strip_prefix(prefix))
    .ok_or("Invalid Discord webhook URL")?;
    let (id, token) = rest.split_once('/').ok_or("Invalid Discord webhook URL")?;
    if !snowflake(id)
        || token.len() < 10
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("Invalid Discord webhook URL");
    }
    Ok(trimmed)
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Discord {
    #[serde(default, skip_serializing)]
    pub test_id: Option<u64>,
    #[serde(default, skip_serializing)]
    pub preview_all_id: Option<u64>,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    display_mode: String,
    #[serde(default)]
    account_label: String,
    #[serde(default)]
    webhook_url: String,
    #[serde(default)]
    bot_token: String,
    #[serde(default)]
    channel_id: String,
    #[serde(default)]
    user_id: String,
    #[serde(default)]
    events: HashMap<String, bool>,
    #[serde(default)]
    pings: HashMap<String, bool>,
}

fn discord_path() -> std::path::PathBuf {
    config_path().with_file_name("discord.dat")
}

impl Discord {
    pub fn load() -> Self {
        let Ok(mut raw) = fs::read(discord_path()) else {
            return Self::default();
        };
        crate::alts::protect(&mut raw, false)
            .ok()
            .and_then(|plain| serde_json::from_slice(&plain).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let mut data = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        let encrypted = crate::alts::protect(&mut data, true).map_err(|e| e.to_string())?;
        let path = discord_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(path, encrypted).map_err(|e| e.to_string())
    }
}

fn snowflake(s: &str) -> bool {
    (15..=20).contains(&s.len())
        && s.bytes().all(|c| c.is_ascii_digit())
        && s.parse::<u64>().is_ok()
}
impl Discord {
    pub fn uses_live_card(&self) -> bool {
        self.display_mode != "feed"
    }

    pub fn should_ping(&self, event: &str) -> bool {
        self.pings
            .get(event)
            .copied()
            .unwrap_or_else(|| default_ping(event))
    }

    pub fn event_enabled(&self, event: &str) -> bool {
        self.enabled && self.events.get(event) == Some(&true)
    }

    fn resolved_label<'a>(&'a self, meta: &'a RunMeta) -> &'a str {
        let custom = self.account_label.trim();
        if !custom.is_empty() {
            return custom;
        }
        let fallback = meta.label.trim();
        if !fallback.is_empty() {
            return fallback;
        }
        if !meta.role.is_empty() && meta.role != "off" {
            return meta.role.as_str();
        }
        ""
    }

    fn webhook_username(&self, meta: &RunMeta) -> Option<String> {
        if self.mode == "discord-bot" {
            return None;
        }
        let label = self.resolved_label(meta);
        if label.is_empty() {
            Some("RBC Macro".to_owned())
        } else {
            Some(truncate_chars(format!("RBC Macro · {label}"), 80))
        }
    }

    fn endpoint(&self) -> Result<String, &'static str> {
        if !self.user_id.is_empty() && !snowflake(&self.user_id) {
            return Err("Invalid user ID");
        }
        if self.mode == "discord-bot" {
            if !snowflake(&self.channel_id)
                || self.bot_token.is_empty()
                || !self
                    .bot_token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            {
                return Err("Check bot token and channel ID");
            }
            return Ok(format!(
                "https://discord.com/api/v10/channels/{}/messages",
                self.channel_id
            ));
        }
        let base = parse_webhook_base(&self.webhook_url)?;
        Ok(format!("{base}?wait=true"))
    }
    pub fn same_destination(&self, other: &Self) -> bool {
        self.mode == other.mode
            && self.webhook_url.trim() == other.webhook_url.trim()
            && self.channel_id == other.channel_id
            && self.bot_token == other.bot_token
    }
    pub fn wants_rewards(&self) -> bool {
        self.enabled
            && self.events.get("runSummary") == Some(&true)
            && self.events.get("rewardScreenshot") == Some(&true)
            && self.endpoint().is_ok()
    }
    pub fn wants_live_quest(&self) -> bool {
        self.enabled && self.events.get("liveQuest") == Some(&true) && self.endpoint().is_ok()
    }
    pub fn test_delivery(&self, meta: &RunMeta) -> Result<(), String> {
        let mode = if self.mode == "discord-bot" {
            "Discord Bot"
        } else {
            "Webhook"
        };
        let layout = if self.uses_live_card() {
            "Live Card"
        } else {
            "Event Feed"
        };
        let mut msg = Message::line(
            "test",
            0x22C55E,
            format!("Discord connected · {mode} · {layout}"),
        );
        msg.alert = false;
        self.apply_meta(&mut msg, meta, true);
        self.post(&msg, None).map(|_| ())
    }
    fn apply_meta(&self, message: &mut Message, _meta: &RunMeta, preview: bool) {
        if preview {
            message.alert = false;
        } else {
            message.alert = message.alert && self.should_ping(message.event);
        }
        let stamp = time_prefix(unix_now());
        if let Some(obj) = message.embed.as_object_mut() {
            obj.remove("title");
            obj.remove("footer");
            obj.remove("timestamp");
            obj.remove("fields");
            let text = obj
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned();
            if !text.starts_with("[<t:") {
                let line = if text.is_empty() {
                    stamp
                } else {
                    format!("{stamp} {text}")
                };
                obj.insert("description".to_owned(), json!(line));
            }
        }
    }
    fn post(&self, message: &Message, png: Option<&[u8]>) -> Result<Option<String>, String> {
        self.post_with_meta(message, png, &RunMeta::default())
    }
    fn post_with_meta(
        &self,
        message: &Message,
        png: Option<&[u8]>,
        meta: &RunMeta,
    ) -> Result<Option<String>, String> {
        self.send_to(self.endpoint()?, false, message, png, meta)
    }
    fn patch_with_meta(
        &self,
        message_id: &str,
        message: &Message,
        png: Option<&[u8]>,
        meta: &RunMeta,
    ) -> Result<(), String> {
        let url = self.edit_endpoint(message_id)?;
        self.send_to(url, true, message, png, meta).map(|_| ())
    }
    fn send_to(
        &self,
        url: String,
        is_patch: bool,
        message: &Message,
        png: Option<&[u8]>,
        meta: &RunMeta,
    ) -> Result<Option<String>, String> {
        for attempt in 0..3 {
            match self.send_once(&url, is_patch, message, png, meta) {
                Ok(id) => return Ok(id),
                Err(DeliveryError::Failed(e)) => return Err(e),
                Err(DeliveryError::RateLimited(delay)) if attempt < 2 => thread::sleep(delay),
                Err(DeliveryError::RateLimited(_)) => break,
            }
        }
        Err("HTTP 429".into())
    }

    fn send_once(
        &self,
        url: &str,
        is_patch: bool,
        message: &Message,
        png: Option<&[u8]>,
        meta: &RunMeta,
    ) -> Result<Option<String>, DeliveryError> {
        let mut payload = json!({"embeds":[message.embed],"allowed_mentions":{"parse":[]}});
        if !is_patch {
            if let Some(name) = self.webhook_username(meta) {
                payload["username"] = json!(name);
            }
        }
        if message.alert && !self.user_id.is_empty() {
            payload["content"] = json!(format!("<@{}>", self.user_id));
            payload["allowed_mentions"]["users"] = json!([self.user_id]);
        }
        if is_patch && png.is_some() {
            payload["attachments"] = json!([]);
        }
        let (mime, body) = match png {
            Some(data) => multipart(payload, data, message.filename),
            None => (
                "application/json".to_owned(),
                payload.to_string().into_bytes(),
            ),
        };
        let mut req = if is_patch {
            DISCORD_HTTP.patch(url)
        } else {
            DISCORD_HTTP.post(url)
        };
        if self.mode == "discord-bot" {
            req = req.header("Authorization", format!("Bot {}", self.bot_token));
        }
        let mut response =
            req.header("Content-Type", &mime)
                .send(&body[..])
                .map_err(|e| match e {
                    ureq::Error::StatusCode(429) => {
                        DeliveryError::RateLimited(Duration::from_secs(2))
                    }
                    ureq::Error::StatusCode(c) => DeliveryError::Failed(format!("HTTP {c}")),
                    _ => DeliveryError::Failed("Connection failed".into()),
                })?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().unwrap_or_default();
        match status {
            200..=299 => Ok(serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v.get("id").and_then(|id| id.as_str()).map(str::to_owned))),
            429 => {
                let header = response
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok());
                Err(DeliveryError::RateLimited(parse_retry_after(header, &text)))
            }
            _ => Err(DeliveryError::Failed(format!("HTTP {status}"))),
        }
    }

    pub fn edit_endpoint(&self, message_id: &str) -> Result<String, String> {
        if !snowflake(message_id) {
            return Err("Invalid message ID".into());
        }
        if self.mode == "discord-bot" {
            if !snowflake(&self.channel_id)
                || self.bot_token.is_empty()
                || !self
                    .bot_token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            {
                return Err("Check bot token and channel ID".into());
            }
            return Ok(format!(
                "https://discord.com/api/v10/channels/{}/messages/{message_id}",
                self.channel_id
            ));
        }
        let base = parse_webhook_base(&self.webhook_url)?;
        Ok(format!("{base}/messages/{message_id}"))
    }

    fn upsert_live(
        &self,
        message_id: &mut Option<String>,
        message: &Message,
        png: Option<&[u8]>,
        meta: &RunMeta,
    ) -> Result<(), DeliveryError> {
        if let Some(id) = message_id.as_deref() {
            let url = self.edit_endpoint(id).map_err(DeliveryError::Failed)?;
            match self.send_once(&url, true, message, png, meta) {
                Err(DeliveryError::Failed(e)) if e == "HTTP 404" => *message_id = None,
                other => return other.map(|_| ()),
            }
        }
        let url = self
            .endpoint()
            .map_err(|e| DeliveryError::Failed(e.into()))?;
        *message_id = self.send_once(&url, false, message, png, meta)?;
        Ok(())
    }

    pub fn send_all_previews(&self, meta: &RunMeta, log: &LogFn) -> Result<usize, String> {
        self.endpoint()?;
        let preview_meta = RunMeta {
            preset: if meta.preset.trim().is_empty() {
                "blue".to_owned()
            } else {
                meta.preset.clone()
            },
            label: meta.label.clone(),
            role: meta.role.clone(),
            aim: meta.aim.max(10),
        };
        let mut sent = 0usize;
        let pace = || thread::sleep(Duration::from_millis(650));

        let mut card_v1 = Message::live_card(
            "● Running · R4/10",
            0x5865F2,
            "Gathering in Pine Tree Forest",
            Some("Pine Tree Pollen (4.20)"),
            Some("Pine Tree Forest"),
            Some(340),
            Totals {
                red: 0,
                white: 0,
                blue: 2,
                glitched: 0,
            },
            262,
        );
        self.apply_meta(&mut card_v1, &preview_meta, true);
        let card_id = self.post_with_meta(&card_v1, None, &preview_meta)?;
        sent += 1;
        pace();
        if let Some(id) = card_id {
            let mut card_v2 = Message::live_card(
                "● Running · R5/10",
                0x5865F2,
                "Card edited in place (live update demo)",
                Some("Blue Flower Pollen (4.85) · Goo"),
                Some("Blue Flower Field"),
                Some(410),
                Totals {
                    red: 0,
                    white: 0,
                    blue: 3,
                    glitched: 0,
                },
                338,
            );
            self.apply_meta(&mut card_v2, &preview_meta, true);
            let _ = self.patch_with_meta(&id, &card_v2, None, &preview_meta);
            pace();
        }

        let death_png = sample_png("death");
        let quest_png = sample_png("quest");
        let reward_png_bytes = sample_png("rewards");

        let mut samples: Vec<(Message, Option<&[u8]>)> = vec![
            (Message::process(ProcessState::Started, &preview_meta), None),
            (Message::process(ProcessState::Paused, &preview_meta), None),
            (Message::process(ProcessState::Resumed, &preview_meta), None),
            (Message::process(ProcessState::Stopped, &preview_meta), None),
            (
                Message::quest_detected(
                    5,
                    "Blue Flower Pollen",
                    "Mushroom Pollen",
                    4.85,
                    1.90,
                    1,
                    true,
                    "Blue Flower Pollen",
                ),
                None,
            ),
            (Message::pathing(5, "Traveling: Blue Flower Field"), None),
            (Message::cogs(5, 410, Some(340)), None),
            (Message::round_complete(5, 10, Some(74), 338), None),
            (Message::digital_bee(10, DriveToBuy::Blue), None),
            (Message::drives_started(10, DriveToBuy::Blue), None),
            (Message::robo_pass("Collected free Robo Pass."), None),
            (
                Message::round_failed(7, "Pollen requirement not met in time."),
                None,
            ),
            (
                Message::unexpected_death(7, "Defeated by Cogmower."),
                death_png.as_deref(),
            ),
            (Message::disconnected(7), None),
            (Message::error("OCR or AI model unavailable."), None),
            (
                Message::hourly_drives(Totals {
                    blue: 9,
                    ..Default::default()
                }),
                None,
            ),
            (Message::quest_snapshot(5), quest_png.as_deref()),
            (
                Message::summary_preview(
                    "Challenge finished.",
                    10,
                    10,
                    10,
                    684,
                    Some(125),
                    Totals {
                        red: 0,
                        white: 0,
                        blue: 4,
                        glitched: 0,
                    },
                    "won",
                ),
                reward_png_bytes.as_deref(),
            ),
            (
                Message::summary_preview(
                    "Round 7 failed: Pollen requirement not met in time.",
                    7,
                    6,
                    10,
                    412,
                    Some(80),
                    Totals::default(),
                    "failed",
                ),
                None,
            ),
        ];

        for (mut msg, png) in samples.drain(..) {
            self.apply_meta(&mut msg, &preview_meta, true);
            if let Err(e) = self.post_with_meta(&msg, png, &preview_meta) {
                log("WARN", format!("Preview '{}' failed: {e}", msg.event));
                return Err(format!("Stopped after {sent} previews ({e})"));
            }
            sent += 1;
            pace();
        }
        Ok(sent)
    }
}

struct LiveSlot<T> {
    pending: Option<T>,
    urgent: bool,
    closed: bool,
}

struct LiveFeed<T> {
    slot: Arc<(Mutex<LiveSlot<T>>, Condvar)>,
}

impl<T: Send + 'static> LiveFeed<T> {
    fn spawn(
        mut deliver: impl FnMut(&T) -> Result<(), DeliveryError> + Send + 'static,
        label: &'static str,
        log: LogFn,
    ) -> Self {
        let slot = Arc::new((
            Mutex::new(LiveSlot {
                pending: None,
                urgent: false,
                closed: false,
            }),
            Condvar::new(),
        ));
        let worker = Arc::clone(&slot);
        thread::spawn(move || {
            let (lock, wake) = &*worker;
            let mut next = Instant::now();
            let mut earliest = next;
            let mut retries = 0;
            loop {
                let item = {
                    let mut state = lock.lock().unwrap();
                    loop {
                        if state.closed {
                            return;
                        }
                        if state.pending.is_none() {
                            state = wake.wait(state).unwrap();
                            continue;
                        }
                        let due = if state.urgent {
                            earliest
                        } else {
                            next.max(earliest)
                        };
                        let wait = due.saturating_duration_since(Instant::now());
                        if wait.is_zero() {
                            state.urgent = false;
                            break state.pending.take().unwrap();
                        }
                        state = wake.wait_timeout(state, wait).unwrap().0;
                    }
                };
                let start = Instant::now();
                next = start + LIVE_EDIT_INTERVAL;
                earliest = start + URGENT_EDIT_INTERVAL;
                match deliver(&item) {
                    Ok(()) => retries = 0,
                    Err(DeliveryError::RateLimited(delay)) => {
                        earliest = Instant::now() + delay;
                        let mut state = lock.lock().unwrap();
                        if state.closed {
                            return;
                        }
                        if state.pending.is_none() && retries < 2 {
                            state.pending = Some(item);
                            retries += 1;
                        } else {
                            retries = 0;
                        }
                    }
                    Err(DeliveryError::Failed(e)) => {
                        retries = 0;
                        (log)("WARN", format!("Discord {label} failed: {e}."));
                        earliest = Instant::now() + Duration::from_secs(2);
                    }
                }
            }
        });
        Self { slot }
    }

    fn replace(&self, item: T, urgent: bool) {
        let (lock, wake) = &*self.slot;
        let mut state = lock.lock().unwrap();
        state.pending = Some(item);
        state.urgent |= urgent;
        wake.notify_one();
    }
}

impl<T> Drop for LiveFeed<T> {
    fn drop(&mut self) {
        let (lock, wake) = &*self.slot;
        let mut state = lock.lock().unwrap();
        state.closed = true;
        state.pending = None;
        wake.notify_one();
    }
}

struct QuestFrame {
    captured: Instant,
    round: u32,
    image: CapturedImage,
}

pub struct LiveQuestUpdater {
    feed: LiveFeed<QuestFrame>,
}

impl LiveQuestUpdater {
    pub fn spawn(discord: Discord, log: LogFn) -> Option<Self> {
        if !discord.wants_live_quest() || !LIVE_QUEST_ENABLED.load(Ordering::Acquire) {
            return None;
        }
        let mut message_id = None;
        let mut last_png = None;
        let meta = RunMeta::default();
        let feed = LiveFeed::spawn(
            move |frame: &QuestFrame| {
                if !LIVE_QUEST_ENABLED.load(Ordering::Acquire)
                    || frame.captured.elapsed() > QUEST_MAX_AGE
                {
                    return Ok(());
                }
                let png = reward_png(&frame.image).ok_or_else(|| {
                    DeliveryError::Failed("Could not encode quest screenshot".into())
                })?;
                if last_png.as_ref() == Some(&png) {
                    return Ok(());
                }
                let mut msg = Message::quest_snapshot(frame.round);
                discord.apply_meta(&mut msg, &meta, false);
                discord.upsert_live(&mut message_id, &msg, Some(&png), &meta)?;
                last_png = Some(png);
                Ok(())
            },
            "live quest",
            log,
        );
        Some(Self { feed })
    }

    pub fn push(&self, round: u32, image: CapturedImage, captured: Instant) {
        if LIVE_QUEST_ENABLED.load(Ordering::Acquire) {
            self.feed.replace(
                QuestFrame {
                    captured,
                    round,
                    image,
                },
                false,
            );
        }
    }
}

fn multipart(mut payload: serde_json::Value, png: &[u8], filename: &str) -> (String, Vec<u8>) {
    const BOUNDARY: &str = "----RbcMacroRewardsAttachment7b29f56cb1";
    payload["attachments"] = json!([{"id":0,"filename":filename}]);
    payload["embeds"][0]["image"] = json!({"url":format!("attachment://{filename}")});
    let mut body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{payload}\r\n--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"files[0]\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n"
    ).into_bytes();
    body.extend_from_slice(png);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={BOUNDARY}"), body)
}

struct Message {
    event: &'static str,
    embed: serde_json::Value,
    alert: bool,
    image: Option<CapturedImage>,
    filename: &'static str,
}

impl Message {
    fn color_for(event: &str) -> u32 {
        match event {
            "macroProcess" => 0x22C55E,
            "pathing" => 0x38BDF8,
            "questDetection" => 0x6366F1,
            "digitalBee" => 0x14B8A6,
            "drives" => 0x38BDF8,
            "unexpectedDeaths" => 0xE11D48,
            "roboPass" => 0xF59E0B,
            "roundCompletes" => 0x10B981,
            "roundFails" => 0xF97316,
            "errors" => 0xEF4444,
            "disconnects" => 0xF59E0B,
            "cogsReward" => 0xEAB308,
            "hourlyDrives" => 0x8B5CF6,
            "runSummary" => 0x22C55E,
            "liveQuest" => 0x0EA5E9,
            _ => 0x5865F2,
        }
    }

    fn line(event: &'static str, color: u32, text: impl Into<String>) -> Self {
        Self {
            event,
            embed: json!({"description": text.into(), "color": color}),
            alert: default_ping(event),
            image: None,
            filename: "rewards.png",
        }
    }

    fn new(event: &'static str, text: impl Into<String>) -> Self {
        Self::line(event, Self::color_for(event), text)
    }

    fn process(state: ProcessState, meta: &RunMeta) -> Self {
        let (text, color) = match state {
            ProcessState::Started => {
                let mut parts = vec!["Macro started".to_owned()];
                if !meta.preset.trim().is_empty() {
                    parts.push(meta.preset.trim().to_ascii_uppercase());
                }
                if meta.aim > 0 {
                    parts.push(format!("Aim R{}", meta.aim));
                }
                (parts.join(" · "), 0x22C55E)
            }
            ProcessState::Paused => ("Macro paused".to_owned(), 0x64748B),
            ProcessState::Resumed => ("Macro resumed".to_owned(), 0x22C55E),
            ProcessState::Stopped => ("Macro stopped".to_owned(), 0xEF4444),
        };
        Self::line("macroProcess", color, text)
    }

    #[allow(clippy::too_many_arguments)]
    fn quest_detected(
        round: u32,
        quest_a: &str,
        quest_b: &str,
        rating_a: f32,
        rating_b: f32,
        picked: u8,
        has_goo: bool,
        chosen: &str,
    ) -> Self {
        let (other, other_rating, picked_rating) = if picked == 2 {
            (quest_a, rating_a, rating_b)
        } else {
            (quest_b, rating_b, rating_a)
        };
        let goo = if has_goo { ", Goo" } else { "" };
        Self::new(
            "questDetection",
            format!("R{round} · Quest: **{chosen}** ({picked_rating:.2}{goo}) vs {other} ({other_rating:.2})"),
        )
    }

    fn pathing(round: u32, dest: impl Into<String>) -> Self {
        let dest = dest.into();
        let prefix = if round > 0 {
            format!("R{round} · ")
        } else {
            String::new()
        };
        Self::new("pathing", format!("{prefix}{dest}"))
    }

    fn cogs(round: u32, amount: u32, prev: Option<u32>) -> Self {
        let prefix = if round > 0 {
            format!("R{round} · ")
        } else {
            String::new()
        };
        let delta = prev
            .map(|p| {
                let diff = amount as i64 - p as i64;
                if diff >= 0 {
                    format!(" (+{diff})")
                } else {
                    format!(" ({diff})")
                }
            })
            .unwrap_or_default();
        Self::new("cogsReward", format!("{prefix}Cogs: **{amount}**{delta}"))
    }

    fn round_complete(round: u32, aim: u32, round_secs: Option<u64>, elapsed_secs: u64) -> Self {
        let progress = if aim > 0 {
            format!("**{round}/{aim}**")
        } else {
            format!("**{round}**")
        };
        let timing = match round_secs {
            Some(rs) => format!(
                "{} (total {})",
                format_duration(rs),
                format_duration(elapsed_secs)
            ),
            None => format_duration(elapsed_secs),
        };
        Self::new(
            "roundCompletes",
            format!("Round {progress} cleared · {timing}"),
        )
    }

    fn digital_bee(round: u32, drive: DriveToBuy) -> Self {
        Self::new(
            "digitalBee",
            format!("**Digital Bee** found on Round **{round}** · Starting {drive:?} Drives"),
        )
    }

    fn drives_started(round: u32, drive: DriveToBuy) -> Self {
        let prefix = if round > 0 {
            format!("R{round} · ")
        } else {
            String::new()
        };
        Self::new(
            "drives",
            format!("{prefix}Buying & using **{drive:?} Drives**"),
        )
    }

    fn robo_pass(text: impl Into<String>) -> Self {
        Self::new("roboPass", text)
    }

    fn round_failed(round: u32, reason: impl Into<String>) -> Self {
        Self::new(
            "roundFails",
            format!("Round **{round}** failed · {}", reason.into()),
        )
    }

    fn unexpected_death(round: u32, reason: impl Into<String>) -> Self {
        let prefix = if round > 0 {
            format!("R{round} · ")
        } else {
            String::new()
        };
        let mut msg = Self::new(
            "unexpectedDeaths",
            format!("{prefix}Unexpected death · {}", reason.into()),
        );
        msg.filename = "death.png";
        msg
    }

    fn disconnected(round: u32) -> Self {
        let prefix = if round > 0 {
            format!("R{round} · ")
        } else {
            String::new()
        };
        Self::new(
            "disconnects",
            format!("{prefix}Disconnected · Reconnecting to Roblox…"),
        )
    }

    fn error(text: impl Into<String>) -> Self {
        Self::new("errors", format!("Error · {}", text.into()))
    }

    fn hourly_drives(delta: Totals) -> Self {
        Self::new(
            "hourlyDrives",
            format!("Last hour · {}", format_drives(delta)),
        )
    }

    fn quest_snapshot(round: u32) -> Self {
        let mut msg = Self::new("liveQuest", format!("R{round} · Live quest"));
        msg.filename = "quest.png";
        msg
    }

    #[allow(clippy::too_many_arguments)]
    fn live_card(
        heading: &str,
        color: u32,
        status: &str,
        quest: Option<&str>,
        field: Option<&str>,
        cogs: Option<u32>,
        drives: Totals,
        elapsed_secs: u64,
    ) -> Self {
        let mut details = Vec::new();
        if let Some(q) = quest {
            details.push(q.to_owned());
        }
        if let Some(f) = field {
            details.push(f.to_owned());
        }
        if let Some(c) = cogs {
            details.push(format!("{c} Cogs"));
        }
        details.push(format_drives(drives));
        let text = format!(
            "**{heading}** · {}\n{}\n{status}",
            format_duration(elapsed_secs),
            details.join(" · "),
        );
        let mut msg = Self::line("liveCard", color, text);
        msg.alert = false;
        msg
    }

    #[allow(clippy::too_many_arguments)]
    fn summary_preview(
        reason: &str,
        _last_round: u32,
        completed: u32,
        aim: u32,
        elapsed_secs: u64,
        last_cogs: Option<u32>,
        drives: Totals,
        outcome: &str,
    ) -> Self {
        let color = match outcome {
            "won" => 0x22C55E,
            "stopped" => 0xF59E0B,
            _ => 0xF43F5E,
        };
        let mut parts = vec![
            reason.to_owned(),
            format!("**{completed}/{aim}** rounds"),
            if completed > 0 {
                format!(
                    "{} (avg {})",
                    format_duration(elapsed_secs),
                    format_duration(elapsed_secs / completed as u64)
                )
            } else {
                format_duration(elapsed_secs)
            },
        ];
        if let Some(cogs) = last_cogs {
            parts.push(format!("{cogs} Cogs"));
        }
        parts.push(format_drives(drives));
        Self::line("runSummary", color, parts.join(" · "))
    }
}

#[derive(Default)]
pub struct RunReport {
    pub round: u32,
    pub completed: u32,
    pub aim: u32,
    pub last_cogs: Option<u32>,
    pub prev_cogs: Option<u32>,
    pub drives: Totals,
    pub image: Option<CapturedImage>,
    pub active_quest: Option<String>,
    pub active_field: Option<String>,
    pub active_status: String,
    pub failed_round_reported: Option<u32>,
    pub failed_reason: Option<String>,
    pub paused: bool,
    run_id: u64,
    started: Option<Instant>,
    round_started: Option<Instant>,
    last_round_secs: Option<u64>,
}

static NEXT_RUN_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl RunReport {
    pub fn start(&mut self, aim: u32) {
        let now = Instant::now();
        *self = Self {
            aim,
            run_id: NEXT_RUN_ID.fetch_add(1, Ordering::Relaxed),
            started: Some(now),
            round_started: Some(now),
            active_status: "Starting challenge…".into(),
            ..Default::default()
        };
    }

    pub fn active(&self) -> bool {
        self.started.is_some()
    }

    pub fn mark_round(&mut self, round: u32) {
        self.round = round;
        self.round_started = Some(Instant::now());
        self.active_quest = None;
        self.active_field = None;
        self.active_status = format!("Round {round} in progress");
    }

    pub fn mark_complete(&mut self, round: u32) -> (Option<u64>, u64) {
        self.completed = round;
        let round_secs = self.round_started.map(|t| t.elapsed().as_secs());
        self.last_round_secs = round_secs;
        let elapsed = self.started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
        self.active_status = format!("Cleared round {round}");
        (round_secs, elapsed)
    }

    pub fn mark_cogs(&mut self, cogs: u32) -> Option<u32> {
        let prev = self.last_cogs;
        self.prev_cogs = prev;
        self.last_cogs = Some(cogs);
        prev
    }

    fn card_message(&self, state: &str) -> Option<Message> {
        let elapsed = self.started?.elapsed().as_secs();
        let aim = self.aim.max(self.round).max(1);
        let (heading, color) = match state {
            "paused" => (format!("❚❚ Paused · R{}/{aim}", self.round), 0xF59E0B),
            "won" => (format!("✓ Cleared · {}/{aim}", self.completed), 0x22C55E),
            "stopped" => (format!("■ Stopped · R{}/{aim}", self.round), 0xF59E0B),
            "failed" => (format!("✕ Ended · R{}/{aim}", self.round), 0xF43F5E),
            _ => (format!("● Running · R{}/{aim}", self.round), 0x5865F2),
        };
        let status = if self.active_status.is_empty() {
            "Active"
        } else {
            &self.active_status
        };
        Some(Message::live_card(
            &heading,
            color,
            status,
            self.active_quest.as_deref(),
            self.active_field.as_deref(),
            self.last_cogs,
            self.drives,
            elapsed,
        ))
    }

    fn finish(&mut self, reason: &str, outcome: &str) -> Option<(u64, Message, Message)> {
        let elapsed = self.started?.elapsed().as_secs();
        let card = self.card_message(outcome)?;
        let run = std::mem::take(self);
        let shown_reason = match (&run.failed_reason, outcome) {
            (Some(fr), "failed") if reason == "Challenge ended early." => fr.as_str(),
            _ => reason,
        };
        let mut message = Message::summary_preview(
            shown_reason,
            run.round,
            run.completed,
            run.aim.max(run.completed).max(1),
            elapsed,
            run.last_cogs,
            run.drives,
            outcome,
        );
        message.image = run.image;
        Some((run.run_id, card, message))
    }
}

struct Event {
    dest: Discord,
    meta: RunMeta,
    message: Message,
}

struct Card {
    event: Event,
    run_id: u64,
}

fn event_worker(logger: LogFn) -> mpsc::SyncSender<Event> {
    let (tx, rx) = mpsc::sync_channel(MAX_EVENT_QUEUE);
    thread::spawn(move || {
        while let Ok(Event {
            dest,
            meta,
            mut message,
        }) = rx.recv()
        {
            let png = message.image.take().and_then(|frame| {
                let bytes = reward_png(&frame);
                if bytes.is_none() {
                    logger(
                        "WARN",
                        "Could not encode the attachment image. Sending text only.".into(),
                    );
                }
                bytes
            });
            let mut result = dest.post_with_meta(&message, png.as_deref(), &meta);
            if png.is_some()
                && matches!(
                    result.as_ref().err().map(String::as_str),
                    Some("HTTP 400" | "HTTP 403" | "HTTP 413")
                )
            {
                logger(
                    "WARN",
                    "Discord rejected the attachment. Sending the summary without it.".into(),
                );
                result = dest.post_with_meta(&message, None, &meta);
            }
            if let Err(e) = result {
                logger("WARN", format!("Discord delivery failed: {e}."));
            }
        }
    });
    tx
}

pub struct Reports {
    pub discord: Discord,
    pub meta: RunMeta,
    events: mpsc::SyncSender<Event>,
    attachments: mpsc::SyncSender<Event>,
    card: LiveFeed<Card>,
    log: LogFn,
}

impl Reports {
    pub fn new(log: LogFn) -> Self {
        let mut active: Option<(u64, Discord)> = None;
        let mut message_id = None;
        let card = LiveFeed::spawn(
            move |card: &Card| {
                let Event {
                    dest,
                    meta,
                    message,
                } = &card.event;
                if active
                    .as_ref()
                    .is_none_or(|(id, d)| *id != card.run_id || !d.same_destination(dest))
                {
                    active = Some((card.run_id, dest.clone()));
                    message_id = None;
                }
                dest.upsert_live(&mut message_id, message, None, meta)
            },
            "live card",
            log.clone(),
        );
        Self {
            discord: Discord::default(),
            meta: RunMeta::default(),
            events: event_worker(log.clone()),
            attachments: event_worker(log.clone()),
            card,
            log,
        }
    }

    pub fn send_process(&self, state: ProcessState) {
        self.enqueue("macroProcess", Message::process(state, &self.meta));
    }
    #[allow(clippy::too_many_arguments)]
    pub fn send_quest(
        &self,
        round: u32,
        quest_a: &str,
        quest_b: &str,
        rating_a: f32,
        rating_b: f32,
        picked: u8,
        has_goo: bool,
        chosen: &str,
    ) {
        self.enqueue(
            "questDetection",
            Message::quest_detected(
                round, quest_a, quest_b, rating_a, rating_b, picked, has_goo, chosen,
            ),
        );
    }
    pub fn send_goo_detected(&self, round: u32) {
        self.enqueue(
            "questDetection",
            Message::new(
                "questDetection",
                format!("R{round} · Tracker confirmed **Goo**. Using gumdrops."),
            ),
        );
    }
    pub fn send_pathing(&self, round: u32, dest: impl Into<String>) {
        self.enqueue("pathing", Message::pathing(round, dest));
    }
    pub fn send_cogs(&self, round: u32, amount: u32, prev: Option<u32>) {
        self.enqueue("cogsReward", Message::cogs(round, amount, prev));
    }
    pub fn send_round_complete(
        &self,
        round: u32,
        aim: u32,
        round_secs: Option<u64>,
        elapsed_secs: u64,
    ) {
        self.enqueue(
            "roundCompletes",
            Message::round_complete(round, aim, round_secs, elapsed_secs),
        );
    }
    pub fn send_digital_bee(&self, round: u32, drive: DriveToBuy) {
        self.enqueue("digitalBee", Message::digital_bee(round, drive));
    }
    pub fn send_drives_started(&self, round: u32, drive: DriveToBuy) {
        self.enqueue("drives", Message::drives_started(round, drive));
    }
    pub fn send_robo_pass(&self, text: impl Into<String>) {
        self.enqueue("roboPass", Message::robo_pass(text));
    }
    pub fn send_round_failed(&self, round: u32, reason: impl Into<String>) {
        self.enqueue("roundFails", Message::round_failed(round, reason));
    }
    pub fn send_death(&self, round: u32, reason: impl Into<String>, image: Option<CapturedImage>) {
        let mut msg = Message::unexpected_death(round, reason);
        msg.image = image;
        self.enqueue("unexpectedDeaths", msg);
    }
    pub fn send_disconnected(&self, round: u32) {
        self.enqueue("disconnects", Message::disconnected(round));
    }
    pub fn send_error(&self, text: impl Into<String>) {
        self.enqueue("errors", Message::error(text));
    }
    pub fn send_hourly_drives(&self, delta: Totals) {
        self.enqueue("hourlyDrives", Message::hourly_drives(delta));
    }
    pub fn update_live_card(&self, run: &RunReport, force: bool) {
        if self.discord.enabled && self.discord.uses_live_card() && self.discord.endpoint().is_ok()
        {
            let state = if run.paused { "paused" } else { "running" };
            if let Some(message) = run.card_message(state) {
                self.send_card(run.run_id, message, force);
            }
        }
    }

    fn send_card(&self, run_id: u64, message: Message, force: bool) {
        self.card.replace(
            Card {
                run_id,
                event: self.event(message),
            },
            force,
        );
    }

    pub fn summary(&self, run: &mut RunReport, reason: &str, outcome: &str) {
        if let Some((run_id, card, mut message)) = run.finish(reason, outcome) {
            if self.discord.enabled
                && self.discord.uses_live_card()
                && self.discord.endpoint().is_ok()
            {
                self.send_card(run_id, card, true);
            }
            if !self.discord.wants_rewards() {
                message.image = None;
            }
            self.enqueue("runSummary", message);
        }
    }

    fn event(&self, mut message: Message) -> Event {
        self.discord.apply_meta(&mut message, &self.meta, false);
        Event {
            dest: self.discord.clone(),
            meta: self.meta.clone(),
            message,
        }
    }

    fn enqueue(&self, event: &'static str, message: Message) {
        if !self.discord.event_enabled(event) || self.discord.endpoint().is_err() {
            return;
        }
        let tx = if message.image.is_some() {
            &self.attachments
        } else {
            &self.events
        };
        if tx.try_send(self.event(message)).is_err() {
            (self.log)("WARN", "Discord queue full.".into());
        }
    }
}

fn sample_png(kind: &str) -> Option<Vec<u8>> {
    let (w, h) = (440u32, 180u32);
    let accent: [u8; 3] = match kind {
        "death" => [225, 29, 72],
        "quest" => [14, 165, 233],
        _ => [34, 197, 94],
    };
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let border = x < 2 || x >= w - 2 || y < 2 || y >= h - 2;
            let bar = y >= 2 && y < 14;
            let card = (28..154).contains(&y) && (22..w - 22).contains(&x);
            let stripe = card && (22..30).contains(&x);
            let line1 = (50..62).contains(&y) && (46..220).contains(&x);
            let line2 = (82..90).contains(&y) && (46..340).contains(&x);
            let line3 = (104..112).contains(&y) && (46..290).contains(&x);
            let pill = (126..140).contains(&y) && (46..136).contains(&x);
            let grid = (x % 24 == 0 || y % 24 == 0) && !card;
            let rgb = if border {
                [51, 65, 85]
            } else if bar || stripe || pill {
                accent
            } else if line1 {
                [226, 232, 240]
            } else if line2 || line3 {
                [100, 116, 139]
            } else if card {
                [30, 41, 59]
            } else if grid {
                [20, 29, 46]
            } else {
                [15, 23, 42]
            };
            bgra.extend_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
        }
    }
    reward_png(&CapturedImage {
        width: w,
        height: h,
        bgra,
    })
}

fn supported_size(width: u32, height: u32) -> bool {
    (1..=16384).contains(&width) && (1..=16384).contains(&height) && width * height <= 33_554_432
}

fn encode_frame(img: &CapturedImage) -> Option<Vec<u8>> {
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;
    if !supported_size(img.width, img.height)
        || img.bgra.len() != (img.width * img.height * 4) as usize
    {
        return None;
    }
    let mut header = img.width.to_be_bytes().to_vec();
    header.extend_from_slice(&img.height.to_be_bytes());
    let mut encoder = ZlibEncoder::new(header, Compression::fast());
    let mut row = Vec::with_capacity(img.width as usize * 3 + 1);
    for pixels in img.bgra.chunks_exact(img.width as usize * 4) {
        row.clear();
        row.push(0);
        for px in pixels.chunks_exact(4) {
            row.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        encoder.write_all(&row).ok()?;
    }
    encoder.finish().ok()
}

fn reward_png(frame: &CapturedImage) -> Option<Vec<u8>> {
    fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
        let mut crc = flate2::Crc::new();
        crc.update(name);
        crc.update(data);
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc.sum().to_be_bytes());
    }
    let encoded = encode_frame(frame)?;
    if encoded.len() > 9 * 1024 * 1024 {
        let mut half = CapturedImage {
            width: frame.width.div_ceil(2),
            height: frame.height.div_ceil(2),
            bgra: Vec::new(),
        };
        for row in frame.bgra.chunks_exact(frame.width as usize * 4).step_by(2) {
            for px in row.chunks_exact(4).step_by(2) {
                half.bgra.extend_from_slice(px);
            }
        }
        drop(encoded);
        return reward_png(&half);
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = encoded[..8].to_vec();
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &encoded[8..]);
    chunk(&mut out, b"IEND", &[]);
    Some(out)
}

fn save_cactus_png(
    dir: &std::path::Path,
    view: &str,
    frame: &CapturedImage,
) -> Result<std::path::PathBuf, String> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let path = dir.join(format!("r10-{ms}-{view}.png"));
    let bytes = reward_png(frame).ok_or("Could not encode Cactus screenshot")?;
    fs::create_dir_all(dir)
        .and_then(|_| fs::write(&path, bytes))
        .map_err(|e| format!("Cannot save {}: {e}", path.display()))?;
    Ok(path)
}

pub fn local_cactus_capture(
    local: Arc<AtomicBool>,
    report: LogFn,
) -> crate::cactus_scan::CactusCapture {
    crate::cactus_scan::CactusCapture {
        local,
        log: report.clone(),
        save: Arc::new(move |view, img| {
            let dir = config_path().with_file_name("cactus-screenshots");
            match save_cactus_png(&dir, view, img) {
                Ok(path) => report("INFO", format!("R10: saved {}", path.display())),
                Err(error) => report("WARN", error),
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drive_totals_survive_multiple_writes() {
        let path = std::env::temp_dir().join(format!("rbc-drives-{}.json", std::process::id()));
        let mut t = Totals::default();
        t.save(&path).unwrap();
        t.blue = 17;
        t.red = 5;
        t.save(&path).unwrap();
        let saved: Totals = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(saved, t);
        assert!(t
            .since(Totals {
                blue: 15,
                ..Totals::default()
            })
            .contains("Blue 2"));
    }
    #[test]
    fn slow_live_upload_and_cooldown_keep_only_the_latest_snapshot() {
        let (sent, received) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        let feed = LiveFeed::spawn(
            move |value: &u32| {
                sent.send((*value, Instant::now())).unwrap();
                if *value == 1 {
                    wait.recv_timeout(Duration::from_secs(3)).unwrap();
                }
                Ok(())
            },
            "test",
            Arc::new(|_, _| {}),
        );
        feed.replace(1, false);
        let (first, started) = received.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(first, 1);
        for n in 2..=10 {
            feed.replace(n, false);
        }
        resume.send(()).unwrap();
        thread::sleep(Duration::from_millis(80));
        feed.replace(11, false);
        let (latest, at) = received.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(latest, 11);
        assert!(at.duration_since(started) >= LIVE_EDIT_INTERVAL - Duration::from_millis(20));
        feed.replace(12, false);
        drop(feed);
        assert!(matches!(
            received.recv_timeout(Duration::from_secs(2)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }

    #[test]
    fn rate_limited_live_edits_respect_backoff_and_refresh_before_retrying() {
        let (sent, received) = mpsc::channel();
        let delay = Duration::from_millis(450);
        let feed = LiveFeed::spawn(
            move |number: &u32| {
                sent.send((*number, Instant::now())).unwrap();
                if *number == 1 {
                    Err(DeliveryError::RateLimited(delay))
                } else {
                    Ok(())
                }
            },
            "test",
            Arc::new(|_, _| {}),
        );
        feed.replace(1, true);
        let (_, start) = received.recv_timeout(Duration::from_secs(2)).unwrap();
        feed.replace(2, true);
        feed.replace(3, false);
        let (latest, at) = received.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(latest, 3);
        assert!(at.duration_since(start) >= delay);
    }

    #[test]
    fn webhook_events_use_separate_text_and_upload_queues() {
        let (events, text) = mpsc::sync_channel(3);
        let (attachments, images) = mpsc::sync_channel(1);
        let log: LogFn = Arc::new(|_, message| panic!("{message}"));
        let reports = Reports {
            discord: Discord {
                enabled: true,
                webhook_url: "https://discord.com/api/webhooks/123456789012345678/abc123456789"
                    .into(),
                events: ["unexpectedDeaths", "questDetection", "roundCompletes"]
                    .into_iter()
                    .map(|name| (name.into(), true))
                    .collect(),
                ..Default::default()
            },
            meta: RunMeta::default(),
            card: LiveFeed::spawn(|_| Ok(()), "test", log.clone()),
            events,
            attachments,
            log,
        };
        reports.send_death(
            8,
            "Died",
            Some(CapturedImage {
                bgra: vec![0; 4],
                width: 1,
                height: 1,
            }),
        );
        reports.send_round_complete(8, 9, Some(72), 770);
        reports.send_goo_detected(9);
        assert_eq!(text.try_recv().unwrap().message.event, "roundCompletes");
        let correction = text.try_recv().unwrap().message;
        assert_eq!(correction.event, "questDetection");
        assert!(correction.embed["description"]
            .as_str()
            .unwrap()
            .contains("Goo"));
        assert_eq!(images.try_recv().unwrap().message.event, "unexpectedDeaths");
    }

    #[test]
    fn discord_delivery_checks_status_and_limits_mentions() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
        };
        for (bot, with_file) in [(true, false), (false, false), (true, true), (false, true)] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/mock", listener.local_addr().unwrap());
            let server = thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&socket);
                let mut auth = None;
                let mut mime = String::new();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                        break;
                    }
                    if let Some((name, v)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("authorization") {
                            auth = Some(v.trim().to_owned());
                        }
                        if name.eq_ignore_ascii_case("content-type") {
                            mime = v.trim().to_owned();
                        }
                        if name.eq_ignore_ascii_case("content-length") {
                            length = v.trim().parse::<usize>().unwrap();
                        }
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let status = if bot { "200 OK" } else { "403 Forbidden" };
                write!(
                    socket,
                    "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
                (auth, mime, body)
            });
            let d = Discord {
                mode: if bot { "discord-bot" } else { "webhook" }.into(),
                bot_token: "dummy".into(),
                user_id: "123456789012345678".into(),
                ..Default::default()
            };
            let message = Message::new(if bot { "errors" } else { "roundCompletes" }, "Example");
            let png = reward_png(&CapturedImage {
                width: 3,
                height: 2,
                bgra: [10, 20, 30, 255].repeat(6),
            })
            .unwrap();
            let res = d.send_to(
                url,
                false,
                &message,
                with_file.then_some(png.as_slice()),
                &RunMeta::default(),
            );
            let (auth, mime, bytes) = server.join().unwrap();
            let body: serde_json::Value = if with_file {
                let boundary = mime.strip_prefix("multipart/form-data; boundary=").unwrap();
                assert!(bytes.starts_with(format!("--{boundary}\r\n").as_bytes()));
                assert!(bytes.ends_with(format!("\r\n--{boundary}--\r\n").as_bytes()));
                assert!(bytes.windows(png.len()).any(|w| w == png));
                let parts = String::from_utf8_lossy(&bytes);
                assert!(parts.contains("name=\"files[0]\"; filename=\"rewards.png\""));
                assert!(parts.contains("Content-Type: image/png"));
                assert!(parts.contains("name=\"payload_json\""));
                let json = parts
                    .split_once("\r\n\r\n")
                    .unwrap()
                    .1
                    .split_once("\r\n")
                    .unwrap()
                    .0;
                let value: serde_json::Value = serde_json::from_str(json).unwrap();
                assert_eq!(
                    value["embeds"][0]["image"]["url"],
                    "attachment://rewards.png"
                );
                assert_eq!(value["attachments"][0]["filename"], "rewards.png");
                value
            } else {
                assert_eq!(mime, "application/json");
                serde_json::from_slice(&bytes).unwrap()
            };
            assert_eq!(auth.as_deref(), bot.then_some("Bot dummy"));
            assert_eq!(body["embeds"][0]["description"], "Example");
            assert_eq!(body["allowed_mentions"]["parse"], json!([]));
            if bot {
                assert_eq!(body["allowed_mentions"]["users"], json!([d.user_id]));
                assert_eq!(res, Ok(None));
            } else {
                assert!(body.get("content").is_none());
                assert_eq!(res, Err("HTTP 403".into()));
            }
        }
    }

    #[test]
    fn cactus_test_saves_both_local_views_without_detections() {
        let dir = std::env::temp_dir().join(format!("rbc-roof-test-{}", std::process::id()));
        let img = CapturedImage {
            width: 1,
            height: 1,
            bgra: vec![42, 18, 30, 255],
        };
        for view in ["view1", "view2"] {
            let file = save_cactus_png(&dir, view, &img).unwrap();
            assert!(file.to_string_lossy().ends_with(&format!("-{view}.png")));
            assert_eq!(fs::read(&file).unwrap(), reward_png(&img).unwrap());
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn reward_image_is_rgb_png_with_the_entire_window() {
        use std::io::Read;
        let img = CapturedImage {
            width: 2,
            height: 2,
            bgra: (0..16).collect(),
        };
        let png = reward_png(&img).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[16..24], &[0, 0, 0, 2, 0, 0, 0, 2]);
        assert_eq!(&png[37..41], b"IDAT");
        let mut pixels = Vec::new();
        flate2::read::ZlibDecoder::new(&png[41..])
            .read_to_end(&mut pixels)
            .unwrap();
        assert_eq!(pixels, [0, 2, 1, 0, 6, 5, 4, 0, 10, 9, 8, 14, 13, 12]);
        assert!(png.ends_with(b"IEND\xaeB\x60\x82"));
    }

    #[test]
    fn recap_counts_only_this_challenge_and_never_repeats() {
        let mut run = RunReport::default();
        assert!(run.finish("idle", "stopped").is_none());
        run.start(10);
        run.round = 10;
        run.completed = 10;
        run.drives.increment(DriveToBuy::Red);
        run.drives.increment(DriveToBuy::Red);
        run.drives.increment(DriveToBuy::White);
        run.drives.glitched = 1;
        run.image = Some(CapturedImage {
            width: 2,
            height: 2,
            bgra: vec![0; 16],
        });
        let (_, card, recap) = run.finish("Finished.", "won").unwrap();
        let card_desc = card.embed["description"].as_str().unwrap();
        assert!(card_desc.contains("Cleared"));
        let desc = recap.embed["description"].as_str().unwrap();
        assert!(desc.contains("**10/10** rounds"));
        assert!(desc.contains("**4** Drives (🔴 2 · ⚪ 1 · 🟣 1)"));
        assert!(!desc.contains("🔵"));
        assert!(recap.image.is_some());
        assert!(!recap.alert);
        assert!(run.finish("duplicate", "stopped").is_none());
        run.start(10);
        let (_, _, next) = run.finish("Stopped.", "stopped").unwrap();
        assert!(next.image.is_none());
        assert!(next.embed["description"]
            .as_str()
            .unwrap()
            .contains("**0** Drives"));
    }

    #[test]
    fn hourly_only_includes_drives_collected_since_baseline() {
        let start = Totals {
            red: 42,
            white: 19,
            blue: 55,
            glitched: 4,
        };
        let report = |now: Totals| Message::hourly_drives(now.since_counts(start)).embed;
        assert_eq!(report(start)["description"], "Last hour · **0** Drives");
        assert_eq!(
            report(Totals { blue: 64, ..start })["description"],
            "Last hour · 🔵 **9** Blue Drives"
        );
        assert_eq!(
            report(Totals {
                red: 43,
                blue: 57,
                glitched: 5,
                ..start
            })["description"],
            "Last hour · **4** Drives (🔴 1 · 🔵 2 · 🟣 1)"
        );
    }

    #[test]
    fn discord_images_require_enabled_summary_and_screenshot_switch() {
        let mut d = Discord {
            enabled: true,
            webhook_url: "https://discord.com/api/webhooks/123456789012345678/abc123456789".into(),
            ..Default::default()
        };
        assert!(!d.wants_rewards());
        assert!(!d.wants_live_quest());
        d.events.insert("runSummary".into(), true);
        assert!(!d.wants_rewards());
        d.events.insert("rewardScreenshot".into(), true);
        assert!(d.wants_rewards());
        d.events.insert("liveQuest".into(), true);
        assert!(d.wants_live_quest());
        d.enabled = false;
        assert!(!d.wants_rewards());
        assert!(!d.wants_live_quest());
        d.enabled = true;
        d.events.insert("runSummary".into(), false);
        assert!(!d.wants_rewards());
        assert!(d.uses_live_card());
        d.display_mode = "feed".into();
        assert!(!d.uses_live_card());
        assert!(d.should_ping("errors"));
        d.pings.insert("errors".into(), false);
        assert!(!d.should_ping("errors"));
        d.pings.insert("digitalBee".into(), true);
        assert!(d.should_ping("digitalBee"));
        let styles: std::collections::HashSet<_> = [
            "runSummary",
            "cogsReward",
            "hourlyDrives",
            "disconnects",
            "errors",
            "roundFails",
            "roundCompletes",
        ]
        .map(|event| Message::new(event, "Test").embed["color"].as_u64().unwrap())
        .into_iter()
        .collect();
        assert_eq!(styles.len(), 7);
    }

    #[test]
    fn destination_is_restricted() {
        let mut d = Discord::default();
        for url in [
            "https://discord.com.example.org/api/webhooks/123456789012345678/abc123456789",
            "https://discord.com/api/webhooks/123456789012345678/abc123456789?test",
        ] {
            d.webhook_url = url.into();
            assert!(d.endpoint().is_err());
        }
        for host in ["discord.com", "ptb.discord.com", "canary.discord.com"] {
            d.webhook_url = format!("https://{host}/api/webhooks/123456789012345678/abc123456789");
            assert!(d.endpoint().unwrap().ends_with("?wait=true"));
            assert!(d
                .edit_endpoint("123456789012345678")
                .unwrap()
                .ends_with("/messages/123456789012345678"));
        }
        d.mode = "discord-bot".into();
        d.channel_id = "123456789012345678".into();
        d.bot_token = "test".into();
        assert!(d.endpoint().unwrap().ends_with("/messages"));
    }

    #[test]
    fn timestamp_and_rate_limit_helpers_work() {
        assert_eq!(time_prefix(1_735_689_600), "[<t:1735689600:T>]");
        assert_eq!(
            parse_retry_after(Some("1.5"), ""),
            Duration::from_millis(1500)
        );
        assert_eq!(
            parse_retry_after(None, r#"{"retry_after": 0.5}"#),
            Duration::from_millis(500)
        );
        assert_eq!(parse_retry_after(Some("999"), ""), MAX_RETRY_AFTER);
        assert!(sample_png("rewards")
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn send_to_retries_429_and_sets_webhook_username() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
            sync::atomic::AtomicUsize,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mock", listener.local_addr().unwrap());
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = calls.clone();
        let server = thread::spawn(move || {
            let mut last_body = Vec::new();
            for i in 0..2 {
                let (mut socket, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&socket);
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                        break;
                    }
                    if let Some((name, v)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            length = v.trim().parse::<usize>().unwrap();
                        }
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                calls_ref.fetch_add(1, Ordering::Relaxed);
                if i == 0 {
                    write!(
                        socket,
                        "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0.25\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                    )
                    .unwrap();
                } else {
                    last_body = body;
                    write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nContent-Length: 27\r\nConnection: close\r\n\r\n{{\"id\":\"999888777666555444\"}}"
                    )
                    .unwrap();
                }
            }
            last_body
        });
        let d = Discord {
            mode: "webhook".into(),
            account_label: "Alt 2".into(),
            ..Default::default()
        };
        let meta = RunMeta {
            preset: "blue".into(),
            label: "Fallback".into(),
            role: "main".into(),
            aim: 10,
        };
        let mut msg = Message::new("roundCompletes", "Done");
        d.apply_meta(&mut msg, &meta, false);
        let id = d.send_to(url, false, &msg, None, &meta).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&server.join().unwrap()).unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        assert_eq!(id.as_deref(), Some("999888777666555444"));
        assert_eq!(body["username"], "RBC Macro · Alt 2");
        let embed = &body["embeds"][0];
        assert!(embed.get("title").is_none());
        assert!(embed.get("footer").is_none());
        assert!(embed.get("timestamp").is_none());
        assert!(embed.get("fields").is_none());
        let desc = embed["description"].as_str().unwrap();
        assert!(desc.starts_with("[<t:") && desc.contains(":T>] Done"));
    }
    #[test]
    fn full_frame_preserves_resolution_and_both_edges() {
        use std::io::Read;
        for (width, height) in [(1366, 768), (1920, 1009), (3440, 1440)] {
            let mut img = CapturedImage {
                width,
                height,
                bgra: [1, 2, 3, 255].repeat((width * height) as usize),
            };
            let end = img.bgra.len();
            img.bgra[end - 4..].copy_from_slice(&[4, 5, 6, 0]);
            let frame = encode_frame(&img).unwrap();
            assert_eq!(frame[..4], width.to_be_bytes());
            assert_eq!(frame[4..8], height.to_be_bytes());
            let mut raw = Vec::new();
            flate2::read::ZlibDecoder::new(&frame[8..])
                .read_to_end(&mut raw)
                .unwrap();
            assert_eq!(raw.len(), ((width * 3 + 1) * height) as usize);
            assert_eq!(&raw[..4], &[0, 3, 2, 1]);
            assert_eq!(&raw[raw.len() - 3..], &[6, 5, 4]);
            assert!(raw
                .chunks_exact((width * 3 + 1) as usize)
                .all(|row| row[0] == 0));
        }
    }

    #[test]
    fn rejects_bad_frames() {
        assert!(supported_size(7680, 4320));
        assert!(!supported_size(0, 768));
        assert!(!supported_size(u32::MAX, u32::MAX));
        assert!(encode_frame(&CapturedImage {
            width: 2,
            height: 1,
            bgra: vec![0; 4]
        })
        .is_none());
    }
}
