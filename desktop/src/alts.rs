use crate::{
    engine::EngineCommand, paths::FieldId, quests::HivePreset, robo_cycle::gathering::Pattern,
};
use hmac_sha256::{Hash, HMAC};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Activity {
    #[default]
    Idle,
    Joining,
    Traveling,
    Gathering,
    Paused,
    Stopping,
    Failed,
}
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    ptr::{null, null_mut},
    sync::mpsc::{self, Sender},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::*,
    System::{Pipes::*, RemoteDesktop::ProcessIdToSessionId},
};

fn random() -> String {
    let mut b = [0; 16];
    getrandom::fill(&mut b).expect("Windows random generator");
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn pipe_name(key: &str) -> String {
    let id: String = Hash::hash(key.as_bytes())[..16]
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect();
    format!(r"\\.\pipe\RBC-Source-{id}")
}

const DISCOVERY_PIPE: &str = r"\\.\pipe\RBC-Macro-Source-Discover";

const CLIENT_ACCESS: u32 = FILE_READ_DATA | FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE;

fn server(name: &str) -> std::io::Result<File> {
    server_with_owner(name, "(A;;GA;;;OW)")
}

fn server_with_owner(name: &str, owner: &str) -> std::io::Result<File> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe {
        let mut sd = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(&format!("D:{owner}(A;;0x{CLIENT_ACCESS:08x};;;AU)")).as_ptr(),
            1,
            &mut sd,
            null_mut(),
        ) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let h = CreateNamedPipeW(
            wide(name).as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            &sa,
        );
        let err = std::io::Error::last_os_error();
        LocalFree(sd);
        if h == INVALID_HANDLE_VALUE {
            return Err(err);
        }
        Ok(File::from_raw_handle(h))
    }
}
fn session() -> u32 {
    let mut id = 0;
    unsafe {
        ProcessIdToSessionId(std::process::id(), &mut id);
    }
    id
}
fn sign(key: &str, v: Value) -> Vec<u8> {
    let payload = v.to_string();
    let mut data = HMAC::mac(payload.as_bytes(), key).to_vec();
    data.extend_from_slice(payload.as_bytes());
    data
}
fn receive(f: &mut File, key: &str) -> Option<Value> {
    receive_json(f, Some(key))
}
fn receive_json(f: &mut File, key: Option<&str>) -> Option<Value> {
    let mut data = [0u8; 2048];
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        let mut available = 0;
        if unsafe {
            PeekNamedPipe(
                f.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                &mut available,
                null_mut(),
            )
        } == 0
        {
            return None;
        }
        if available > 0 {
            let len = f.read(&mut data).ok()?;
            let payload = if let Some(key) = key {
                let payload = data.get(32..len)?;
                let mac = HMAC::mac(payload, key);
                if mac.iter().zip(&data).fold(0u8, |a, (b, c)| a | (b ^ c)) != 0 {
                    return None;
                }
                payload
            } else {
                &data[..len]
            };
            return serde_json::from_slice(payload).ok();
        }
        thread::sleep(Duration::from_millis(2));
    }
    None
}
fn send_json(f: &mut File, v: Value) -> std::io::Result<()> {
    f.write_all(v.to_string().as_bytes())
}
fn valid_key(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Default)]
struct Hub {
    peers: BTreeMap<u32, Peer>,
    pending: BTreeMap<u32, PendingPeer>,
    saved_slots: BTreeMap<String, u8>,
    fields: Vec<FieldId>,
    round: u32,
    goo_field: Option<FieldId>,
    sync_gumdrops: bool,
    idle_field: Option<FieldId>,
    running: bool,
    paused: bool,
}

struct PendingPeer {
    name: String,
    nonce: String,
    seen: Instant,
    approved: bool,
}

fn slot_key(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

fn alt_slots_path() -> std::path::PathBuf {
    crate::config::config_path().with_file_name("alt-gumdrops.json")
}

fn load_alt_slots() -> BTreeMap<String, u8> {
    std::fs::read(alt_slots_path())
        .ok()
        .and_then(|raw| serde_json::from_slice::<BTreeMap<String, u8>>(&raw).ok())
        .map(|map| {
            map.into_iter()
                .filter_map(|(k, v)| (1..=7).contains(&v).then(|| (slot_key(&k), v)))
                .collect()
        })
        .unwrap_or_default()
}

fn save_alt_slots(slots: &BTreeMap<String, u8>) {
    if let Ok(json) = serde_json::to_vec_pretty(slots) {
        let path = alt_slots_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, json);
    }
}
struct Peer {
    activity: Activity,
    name: String,
    field: Option<FieldId>,
    assigned: Option<FieldId>,
    slot: u8,
    slot_override: Option<u8>,
    seen: Instant,
    removed: bool,
}
impl Peer {
    fn gumdrops_slot(&self) -> u8 {
        self.slot_override.unwrap_or(self.slot)
    }
}

impl Hub {
    fn set_preset(&mut self, preset: &str) {
        self.idle_field = Some(match HivePreset::from_str(preset) {
            HivePreset::Red => FieldId::Rose,
            HivePreset::Blue => FieldId::PineTree,
            HivePreset::White => FieldId::Spider,
        });
    }

    fn distribute(&mut self) {
        let mut counts = vec![0usize; self.fields.len()];
        let mut followers = Vec::new();
        for p in self.peers.values_mut().filter(|p| !p.removed) {
            if let Some(field) = p.field {
                p.assigned = Some(field);
                if let Some(i) = self.fields.iter().position(|f| *f == field) {
                    counts[i] += 1;
                }
            } else {
                followers.push(p);
            }
        }
        let limit = counts
            .iter()
            .enumerate()
            .filter(|(_, n)| **n == 0)
            .nth(followers.len())
            .map_or(self.fields.len(), |(i, _)| i);
        let targets = &self.fields[..limit];
        followers.sort_by_key(|p| !p.assigned.is_some_and(|f| targets.contains(&f)));
        for p in followers {
            let best = targets
                .iter()
                .enumerate()
                .min_by_key(|(i, f)| (counts[*i], p.assigned != Some(**f)));
            p.assigned = if let Some((i, &field)) = best {
                counts[i] += 1;
                Some(field)
            } else {
                self.idle_field
            };
        }
    }

    fn poll(&mut self, pipe: &mut File, key: &str) {
        let h = pipe.as_raw_handle();
        unsafe {
            if ConnectNamedPipe(h, null_mut()) == 0 {
                match GetLastError() {
                    ERROR_PIPE_CONNECTED => {}
                    ERROR_NO_DATA => {
                        DisconnectNamedPipe(h);
                        return;
                    }
                    _ => return,
                }
            } else {
                return;
            }
        }
        let mut id = 0;
        if unsafe { GetNamedPipeClientSessionId(h, &mut id) } != 0 {
            if let Some(req) = receive(pipe, key).filter(|r| r["kind"] == "poll") {
                let reply = self.reply(session(), id, &req);
                if pipe.write_all(&sign(key, reply)).is_ok() {
                    let _ = receive(pipe, key);
                }
            }
        }
        unsafe {
            DisconnectNamedPipe(h);
        }
    }
    fn poll_discovery(&mut self, pipe: &mut File, key: &str) {
        let h = pipe.as_raw_handle();
        unsafe {
            if ConnectNamedPipe(h, null_mut()) == 0 {
                match GetLastError() {
                    ERROR_PIPE_CONNECTED => {}
                    ERROR_NO_DATA => {
                        DisconnectNamedPipe(h);
                        return;
                    }
                    _ => return,
                }
            } else {
                return;
            }
        }
        let mut id = 0;
        if unsafe { GetNamedPipeClientSessionId(h, &mut id) } != 0 {
            if let Some(req) = receive_json(pipe, None) {
                let reply = self.discovery_reply(session(), id, &req, key);
                if send_json(pipe, reply).is_ok() {
                    let _ = receive_json(pipe, None);
                }
            }
        }
        unsafe {
            DisconnectNamedPipe(h);
        }
    }
    fn discovery_reply(&mut self, owner: u32, id: u32, req: &Value, key: &str) -> Value {
        let kind = req["kind"].as_str().unwrap_or_default();
        if kind == "probe" {
            return json!({"status":"available","sameSession":id == owner});
        }
        if id == owner {
            return json!({"status":"sameSession"});
        }
        let nonce = req["nonce"].as_str().unwrap_or_default();
        if !valid_key(nonce) {
            return json!({"status":"denied"});
        }
        match kind {
            "join" => {
                if !self.peers.contains_key(&id) && self.peers.len() >= 8 {
                    return json!({"status":"full"});
                }
                if let Some(p) = self.pending.get_mut(&id).filter(|p| p.nonce == nonce) {
                    p.seen = Instant::now();
                    if p.approved {
                        self.pending.remove(&id);
                        return json!({"status":"approved","key":key});
                    }
                    return json!({"status":"pending"});
                }
                let name: String = req["name"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Alt")
                    .chars()
                    .take(32)
                    .collect();
                self.pending.insert(
                    id,
                    PendingPeer {
                        name,
                        nonce: nonce.to_owned(),
                        seen: Instant::now(),
                        approved: false,
                    },
                );
                json!({"status":"pending"})
            }
            "status" => {
                if let Some(p) = self.pending.get_mut(&id).filter(|p| p.nonce == nonce) {
                    p.seen = Instant::now();
                    if p.approved {
                        self.pending.remove(&id);
                        return json!({"status":"approved","key":key});
                    }
                    return json!({"status":"pending"});
                }
                json!({"status":"denied"})
            }
            _ => json!({"status":"denied"}),
        }
    }
    fn reply(&mut self, owner: u32, id: u32, req: &Value) -> Value {
        let mut reply = json!({"nonce":req["nonce"],"action":"disconnect"});
        if id == owner {
            reply["action"] = json!("sameSession");
        } else if self.peers.contains_key(&id) || self.peers.len() < 8 {
            let saved_slots = &self.saved_slots;
            let p = self.peers.entry(id).or_insert_with(|| {
                let name: String = req["name"]
                    .as_str()
                    .unwrap_or("Alt")
                    .chars()
                    .take(32)
                    .collect();
                let slot_override = saved_slots.get(&slot_key(&name)).copied();
                Peer {
                    activity: Activity::Idle,
                    name,
                    field: None,
                    assigned: None,
                    slot: 2,
                    slot_override,
                    seen: Instant::now(),
                    removed: false,
                }
            });
            p.slot = valid_slot(&req["slot"]).unwrap_or(2);
            p.seen = Instant::now();
            p.activity = serde_json::from_value(req["activity"].clone()).unwrap_or_default();
            if !p.removed {
                self.distribute();
                let p = &self.peers[&id];
                reply["action"] = json!(if self.paused { "pause" } else { "run" });
                reply["field"] = json!(self.running.then_some(p.assigned).flatten());
                reply["round"] = json!(if self.fields.is_empty() {
                    0
                } else {
                    self.round
                });
                if self.running
                    && !self.paused
                    && self.sync_gumdrops
                    && self.goo_field.is_some()
                    && self.goo_field == p.assigned
                {
                    reply["gumdrops"] = json!(p.gumdrops_slot());
                }
            }
        }
        reply
    }
    fn snapshot(&self) -> Value {
        let peers: Vec<_> = self
            .peers
            .iter()
            .filter(|(_, p)| !p.removed)
            .map(|(id, p)| {
                json!({
                    "id":id.to_string(),"name":format!("{} · {}",p.name,id),"transport":"ipc",
                    "activity":p.activity,"gumdropsSlot":p.gumdrops_slot(),"assigned":p.assigned,
                    "field":p.field.map_or(json!("follow"),|f|json!(f))
                })
            })
            .collect();
        let pending: Vec<_> = self
            .pending
            .iter()
            .filter(|(_, p)| !p.approved)
            .map(|(id, p)| {
                json!({
                    "id":id.to_string(),"name":format!("{} · {}",p.name,id)
                })
            })
            .collect();
        json!({"role":"main","alts":peers,"pending":pending,"running":self.running,"paused":self.paused,
            "field":self.fields.first().copied().or(self.idle_field),"idleField":self.idle_field})
    }
}
fn valid_slot(value: &Value) -> Option<u8> {
    value
        .as_u64()
        .filter(|n| (1..=7).contains(n))
        .map(|n| n as u8)
}

static ALT_DROP: std::sync::Mutex<Option<(FieldId, u8, Instant)>> = std::sync::Mutex::new(None);

pub fn gumdrops_for(field: FieldId) -> Option<u8> {
    let (target, slot, seen) = (*ALT_DROP.lock().ok()?)?;
    (field == target && seen.elapsed() < Duration::from_millis(1100)).then_some(slot)
}

fn update_drop(reply: &Value) {
    let field: Option<FieldId> = serde_json::from_value(reply["field"].clone()).ok();
    let slot = valid_slot(&reply["gumdrops"]).filter(|_| reply["action"] == "run");
    if let Ok(mut drop) = ALT_DROP.lock() {
        *drop = field.zip(slot).map(|(f, s)| (f, s, Instant::now()));
    }
}

fn poll_main(name: &str, key: &str, account: &str, activity: Activity, slot: u8) -> Option<Value> {
    let mut f = OpenOptions::new()
        .access_mode(CLIENT_ACCESS)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(name)
        .ok()?;
    let nonce = random();
    f.write_all(&sign(
        key,
        json!({"kind":"poll","name":account,"nonce":nonce,"activity":activity,"slot":slot}),
    ))
    .ok()?;
    let reply = receive(&mut f, key).filter(|r| r["nonce"] == nonce)?;
    let _ = f.write_all(&sign(key, json!("ack")));
    Some(reply)
}
fn discovery_call(name: &str, payload: Value) -> Option<Value> {
    let mut f = OpenOptions::new()
        .access_mode(CLIENT_ACCESS)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(name)
        .ok()?;
    send_json(&mut f, payload).ok()?;
    let reply = receive_json(&mut f, None)?;
    let _ = send_json(&mut f, json!("ack"));
    Some(reply)
}
fn probe_discovery() -> Option<bool> {
    let reply = discovery_call(DISCOVERY_PIPE, json!({"kind":"probe"}))?;
    (reply["status"] == "available").then_some(reply["sameSession"] == true)
}
#[derive(Serialize, Deserialize)]
struct Pairing {
    main: bool,
    key: String,
    account: String,
}

fn pairing_path() -> std::path::PathBuf {
    crate::config::config_path().with_file_name("pairing.dat")
}

pub(crate) fn protect(bytes: &mut [u8], encrypt: bool) -> std::io::Result<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        let result = if encrypt {
            CryptProtectData(&input, null(), null(), null(), null(), flags, &mut output)
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                flags,
                &mut output,
            )
        };
        if result == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let data = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(data)
    }
}

fn remember(main: bool, key: &str, account: &str) -> std::io::Result<()> {
    let mut data = serde_json::to_vec(&Pairing {
        main,
        key: key.to_owned(),
        account: account.to_owned(),
    })?;
    std::fs::write(pairing_path(), protect(&mut data, true)?)
}

fn saved_pairing() -> Option<Pairing> {
    let mut data = std::fs::read(pairing_path()).ok()?;
    let saved: Pairing = serde_json::from_slice(&protect(&mut data, false).ok()?).ok()?;
    (saved.key.len() == 32 && saved.key.bytes().all(|b| b.is_ascii_hexdigit())).then_some(saved)
}

pub fn spawn(out: Sender<EngineCommand>, cfg: &crate::config::MacroConfig) -> Sender<Value> {
    let preset = cfg.preset.clone();
    let mut slot = cfg.gumdrops_slot;
    let sync_gumdrops = cfg.sync_alt_gumdrops;
    let saved_name = cfg.alt_name.clone();
    let (tx, rx) = mpsc::channel::<Value>();
    thread::spawn(move || {
        let mut pipe = None;
        let mut discover_pipe = None;
        let mut discover_nonce = String::new();
        let mut requested = false;
        let mut main_found = false;
        let mut last_probe = None::<Instant>;
        let mut key = String::new();
        let mut hub = Hub::default();
        hub.saved_slots = load_alt_slots();
        hub.sync_gumdrops = sync_gumdrops;
        let mut previous = Value::Null;
        let mut last_seen = Instant::now();
        let mut last_poll = None::<Instant>;
        let mut target = Value::Null;
        let mut role = "off";
        let mut info = String::new();
        let mut account = String::new();
        let mut activity = Activity::Idle;
        let mut remembered = false;
        if let Some(saved) = saved_pairing() {
            key = saved.key;
            account = if saved_name.trim().is_empty() {
                saved.account
            } else {
                saved_name
            };
            remembered = true;
            if saved.main {
                hub.set_preset(&preset);
                match server(&pipe_name(&key)) {
                    Ok(f) => {
                        pipe = Some(f);
                        discover_pipe = server(DISCOVERY_PIPE).ok();
                        role = "main";
                    }
                    Err(e) => info = format!("Cannot restore main session: {e}"),
                }
            } else {
                role = "connecting";
                info = "Waiting for the saved main session…".into();
            }
        }
        loop {
            match rx.recv_timeout(Duration::from_millis(if pipe.is_some() { 12 } else { 100 })) {
                Ok(msg) => {
                    let id = msg["id"]
                        .as_str()
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or_default();
                    match msg["action"].as_str().unwrap_or_default() {
                        "connect" | "disconnect" | "discover" => {
                            activity = Activity::Idle;
                            pipe = None;
                            discover_pipe = None;
                            discover_nonce.clear();
                            requested = false;
                            update_drop(&Value::Null);
                            hub = Hub {
                                saved_slots: std::mem::take(&mut hub.saved_slots),
                                sync_gumdrops: hub.sync_gumdrops,
                                ..Hub::default()
                            };
                            target = Value::Null;
                            role = "off";
                            info.clear();
                            remembered = false;
                            last_probe = None;
                            if let Err(e) = std::fs::remove_file(pairing_path()) {
                                if e.kind() != std::io::ErrorKind::NotFound {
                                    info = "Could not clear the saved pairing.".into();
                                }
                            }
                            let _ = out.send(EngineCommand::Follow(None, false));
                            if msg["action"] == "discover" {
                                account = msg["account"]
                                    .as_str()
                                    .filter(|s| !s.trim().is_empty())
                                    .unwrap_or("Alt")
                                    .to_string();
                                discover_nonce = random();
                                role = "requesting";
                                info = "Waiting for approval on the main session…".into();
                                last_seen = Instant::now();
                                last_poll = None;
                            } else if msg["action"] == "connect" {
                                key = msg["key"].as_str().unwrap_or("").trim().to_owned();
                                account = msg["account"]
                                    .as_str()
                                    .filter(|s| !s.trim().is_empty())
                                    .unwrap_or("Alt")
                                    .to_string();
                                if key.is_empty() {
                                    hub.set_preset(msg["preset"].as_str().unwrap_or_default());
                                    key = random();
                                    match server(&pipe_name(&key)) {
                                        Ok(f) => {
                                            pipe = Some(f);
                                            discover_pipe = server(DISCOVERY_PIPE).ok();
                                            role = "main";
                                            if remember(true, &key, "").is_err() {
                                                info =
                                                    "Main active. Could not save pairing.".into();
                                            }
                                        }
                                        Err(e) => info = format!("Cannot open pipe: {e}"),
                                    }
                                } else if valid_key(&key) {
                                    role = "connecting";
                                    last_seen = Instant::now();
                                    last_poll = None;
                                } else {
                                    info =
                                        "Enter the 32-character code from the main session.".into();
                                }
                            }
                        }
                        "approve" => {
                            if let Some(p) = hub.pending.get_mut(&id) {
                                p.approved = true;
                            }
                        }
                        "deny" => {
                            hub.pending.remove(&id);
                        }
                        "kick" => {
                            if let Some(p) = hub.peers.get_mut(&id) {
                                p.removed = true;
                            }
                        }
                        "assign" => {
                            if let Some(p) = hub.peers.get_mut(&id) {
                                p.field = serde_json::from_value(msg["field"].clone()).ok();
                            }
                        }
                        "localSlot" => {
                            if let Some(next) = valid_slot(&msg["slot"]) {
                                slot = next;
                                last_poll = None;
                            }
                        }
                        "gumdropsSlot" => {
                            if let (Some(p), Some(slot)) =
                                (hub.peers.get_mut(&id), valid_slot(&msg["slot"]))
                            {
                                p.slot_override = Some(slot);
                                hub.saved_slots.insert(slot_key(&p.name), slot);
                                save_alt_slots(&hub.saved_slots);
                            }
                        }
                        "syncGumdrops" => hub.sync_gumdrops = msg["enabled"] == true,
                        "gooField" => {
                            hub.goo_field = serde_json::from_value(msg["field"].clone()).ok()
                        }
                        "activity" => {
                            activity =
                                serde_json::from_value(msg["value"].clone()).unwrap_or_default();
                            last_poll = None;
                        }
                        "refresh" => previous = Value::Null,
                        "preset" => hub.set_preset(msg["preset"].as_str().unwrap_or_default()),
                        "fields" => {
                            hub.round =
                                serde_json::from_value(msg["round"].clone()).unwrap_or_default();
                            hub.fields =
                                serde_json::from_value(msg["fields"].clone()).unwrap_or_default();
                            if hub.fields.is_empty() {
                                hub.goo_field = None;
                            }
                        }
                        "start" => {
                            hub.running = true;
                            hub.paused = false;
                        }
                        "suspend" => hub.paused = true,
                        "resume" => hub.paused = false,
                        "pause" => {
                            if hub.running {
                                hub.paused = !hub.paused;
                            }
                        }
                        "stop" => {
                            hub.running = false;
                            hub.paused = false;
                        }
                        _ => {}
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
            if let Some(f) = &mut pipe {
                hub.poll(f, &key);
                if let Some(df) = &mut discover_pipe {
                    hub.poll_discovery(df, &key);
                }
                hub.peers
                    .retain(|_, p| p.seen.elapsed() < Duration::from_secs(5));
                hub.pending
                    .retain(|_, p| p.seen.elapsed() < Duration::from_secs(12));
            } else if role == "requesting"
                && last_poll.is_none_or(|t| t.elapsed() > Duration::from_millis(450))
            {
                last_poll = Some(Instant::now());
                let payload = if requested {
                    json!({"kind":"status","nonce":discover_nonce})
                } else {
                    json!({"kind":"join","nonce":discover_nonce,"name":account})
                };
                if let Some(reply) = discovery_call(DISCOVERY_PIPE, payload) {
                    last_seen = Instant::now();
                    match reply["status"].as_str() {
                        Some("pending") => {
                            requested = true;
                            info = "Waiting for approval on the main session…".into();
                        }
                        Some("approved") => {
                            if let Some(approved_key) =
                                reply["key"].as_str().filter(|s| valid_key(s))
                            {
                                key = approved_key.to_owned();
                                discover_nonce.clear();
                                requested = false;
                                role = "connecting";
                                info = "Approved! Connecting…".into();
                                last_poll = None;
                            } else {
                                role = "off";
                                info = "Invalid approval response from main.".into();
                            }
                        }
                        Some("sameSession") => {
                            role = "off";
                            info = "Use a different Windows session for each alt.".into();
                        }
                        Some("full") => {
                            role = "off";
                            info = "Main session already has the maximum number of alts.".into();
                        }
                        _ => {
                            role = "off";
                            info = "Connection request was denied.".into();
                        }
                    }
                } else if last_seen.elapsed() > Duration::from_secs(5) {
                    role = "off";
                    info = "Main session is no longer available.".into();
                }
            } else if role == "off"
                && last_probe.is_none_or(|t| t.elapsed() > Duration::from_secs(2))
            {
                last_probe = Some(Instant::now());
                main_found = probe_discovery() == Some(false);
            } else if matches!(role, "alt" | "connecting")
                && last_poll.is_none_or(|t| t.elapsed() > Duration::from_millis(450))
            {
                last_poll = Some(Instant::now());
                let reply = poll_main(&pipe_name(&key), &key, &account, activity, slot);
                update_drop(reply.as_ref().unwrap_or(&Value::Null));
                if let Some(reply) = reply {
                    last_seen = Instant::now();
                    match reply["action"].as_str() {
                        Some("run" | "pause") => {
                            if role == "connecting" {
                                info.clear();
                                if !remembered && remember(false, &key, &account).is_err() {
                                    info = "Connected. Could not save pairing.".into();
                                }
                                remembered = true;
                            }
                            role = "alt";
                            let round =
                                serde_json::from_value(reply["round"].clone()).unwrap_or_default();
                            let shape = Pattern::for_round(round);
                            let next =
                                json!([reply["field"], reply["action"], shape == Pattern::Square]);
                            if target != next {
                                let field = serde_json::from_value(reply["field"].clone())
                                    .ok()
                                    .map(|f| (f, shape));
                                let _ = out
                                    .send(EngineCommand::Follow(field, reply["action"] == "pause"));
                                target = next;
                            }
                        }
                        Some("sameSession") => {
                            role = "off";
                            info = "Use a different Windows session for each alt.".into();
                        }
                        _ => {
                            role = "off";
                            info = "Disconnected by main.".into();
                        }
                    }
                } else if last_seen.elapsed() > Duration::from_secs(5) {
                    if remembered {
                        if role == "alt" {
                            let _ = out.send(EngineCommand::Follow(None, false));
                            target = Value::Null;
                        }
                        role = "connecting";
                        info = "Waiting for the saved main session…".into();
                    } else {
                        role = "off";
                        info = "Main unavailable. Check the pairing code.".into();
                    }
                }
                if role == "off" {
                    if remembered {
                        let _ = std::fs::remove_file(pairing_path());
                        remembered = false;
                    }
                    target = Value::Null;
                    let _ = out.send(EngineCommand::Follow(None, false));
                }
            }
            let mut state = if role == "main" {
                hub.snapshot()
            } else {
                json!({"role":role,"alts":[],"pending":[],"info":info,"field":target.get(0),"activity":activity,"mainFound":main_found})
            };
            if role == "main" {
                state["info"] = json!(info);
                state["key"] = json!(key);
            }
            if previous != state {
                previous = state.clone();
                if out.send(EngineCommand::Links(state)).is_err() {
                    break;
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follow_uses_main_preset_between_objectives_and_respects_stop() {
        let mut hub = Hub::default();
        let poll = json!({"name":"Collector","nonce":"abc"});
        for (preset, idle) in [("red", "rose"), ("blue", "pine-tree"), ("white", "spider")] {
            hub.set_preset(preset);
            assert!(hub.reply(1, 2, &poll)["field"].is_null());
            hub.running = true;
            assert_eq!(hub.reply(1, 2, &poll)["field"], idle);
            for field in [FieldId::Rose, FieldId::PineTree] {
                hub.fields = vec![field];
                assert_eq!(hub.reply(1, 2, &poll)["field"], json!(field));
            }
            hub.fields.clear();
            assert_eq!(hub.reply(1, 2, &poll)["field"], idle);
            hub.running = false;
        }
    }

    #[test]
    fn round_five_reaches_fixed_and_following_alts_and_clears_between_rounds() {
        let mut hub = Hub {
            running: true,
            fields: vec![FieldId::PineTree],
            round: 5,
            ..Default::default()
        };
        let poll = json!({"name":"Collector","nonce":"abc"});
        assert_eq!(hub.reply(1, 2, &poll)["round"], 5);
        hub.peers.get_mut(&2).unwrap().field = Some(FieldId::Rose);
        assert_eq!(hub.reply(1, 2, &poll)["round"], 5);
        hub.fields.clear();
        assert_eq!(hub.reply(1, 2, &poll)["round"], 0);
        hub.fields.push(FieldId::PineTree);
        hub.round = 6;
        assert_eq!(hub.reply(1, 2, &poll)["round"], 6);
    }

    #[test]
    fn distinct_sessions_follow_or_override_the_main_field() {
        let mut hub = Hub {
            running: true,
            fields: vec![FieldId::PineTree],
            ..Default::default()
        };
        let poll = json!({"name":"Collector","nonce":"abc"});
        assert_eq!(hub.reply(1, 2, &poll)["field"], "pine-tree");
        assert_eq!(hub.snapshot()["alts"][0]["id"], "2");
        assert_eq!(hub.snapshot()["alts"][0]["activity"], "idle");
        hub.reply(1, 2, &json!({"activity":"gathering"}));
        assert_eq!(hub.snapshot()["alts"][0]["activity"], "gathering");
        hub.reply(1, 2, &json!({"activity":"unknown"}));
        assert_eq!(hub.snapshot()["alts"][0]["activity"], "idle");
        hub.peers.get_mut(&2).unwrap().field = Some(FieldId::Rose);
        hub.fields.clear();
        assert_eq!(hub.reply(1, 2, &poll)["field"], "rose");
        assert!(hub.reply(1, 3, &poll)["field"].is_null());
        hub.paused = true;
        assert_eq!(hub.reply(1, 2, &poll)["action"], "pause");
        hub.running = false;
        assert!(hub.reply(1, 2, &poll)["field"].is_null());
        hub.peers.get_mut(&2).unwrap().removed = true;
        assert_eq!(hub.reply(1, 2, &poll)["action"], "disconnect");
        assert_eq!(hub.snapshot()["alts"].as_array().unwrap().len(), 1);
    }
    #[test]
    fn followers_split_and_rebalance_around_fixed_workers() {
        use FieldId::*;
        let mut hub = Hub {
            running: true,
            fields: vec![Rose, PineTree, Spider],
            ..Default::default()
        };
        let poll = json!({});
        assert_eq!(hub.reply(1, 2, &poll)["field"], "rose");
        assert_eq!(hub.reply(1, 3, &poll)["field"], "pine-tree");
        hub.peers.get_mut(&2).unwrap().assigned = Some(Spider);
        assert_eq!(hub.reply(1, 2, &poll)["field"], "rose");
        hub.fields.remove(0);
        assert_eq!(hub.reply(1, 2, &poll)["field"], "spider");
        assert_eq!(hub.reply(1, 3, &poll)["field"], "pine-tree");
        hub.peers.get_mut(&2).unwrap().field = Some(PineTree);
        assert_eq!(hub.reply(1, 3, &poll)["field"], "spider");
        hub.peers.get_mut(&2).unwrap().removed = true;
        assert_eq!(hub.reply(1, 3, &poll)["field"], "pine-tree");
    }

    #[test]
    fn gumdrops_follow_active_goo_field_and_expire_on_lost_contact() {
        use FieldId::*;
        let mut hub = Hub {
            running: true,
            fields: vec![Rose, PineTree],
            ..Default::default()
        };
        let poll = json!({"slot": 4});
        hub.reply(1, 2, &poll);
        hub.reply(1, 3, &poll);
        hub.reply(1, 3, &json!({"slot":5}));
        assert_eq!(hub.snapshot()["alts"][1]["gumdropsSlot"], 5);
        hub.peers.get_mut(&3).unwrap().slot_override = Some(7);
        hub.goo_field = Some(Rose);
        assert!(hub.reply(1, 2, &poll)["gumdrops"].is_null());
        hub.sync_gumdrops = true;
        update_drop(&hub.reply(1, 2, &poll));
        assert_eq!(gumdrops_for(Rose), Some(4));
        assert_eq!(gumdrops_for(PineTree), None);
        assert!(hub.reply(1, 3, &poll)["gumdrops"].is_null());
        hub.goo_field = None;
        update_drop(&hub.reply(1, 2, &poll));
        assert_eq!(gumdrops_for(Rose), None);
        hub.goo_field = Some(PineTree);
        assert!(hub.reply(1, 2, &poll)["gumdrops"].is_null());
        update_drop(&hub.reply(1, 3, &poll));
        assert_eq!(gumdrops_for(PineTree), Some(7));
        ALT_DROP.lock().unwrap().as_mut().unwrap().2 -= Duration::from_secs(2);
        assert_eq!(gumdrops_for(PineTree), None);
        hub.paused = true;
        assert!(hub.reply(1, 3, &poll)["gumdrops"].is_null());
        update_drop(&Value::Null);
        assert_eq!(valid_slot(&json!(0)), None);
        assert_eq!(valid_slot(&json!(8)), None);
    }

    #[test]
    fn pairing_is_encrypted_and_recoverable_by_current_profile() {
        let key = random();
        let mut data = key.as_bytes().to_vec();
        let mut encrypted = protect(&mut data, true).unwrap();
        assert_ne!(encrypted, data);
        assert_eq!(protect(&mut encrypted, false).unwrap(), data);
    }
    #[test]
    fn authenticated_local_pipe() {
        let key = random();
        let name = pipe_name(&key);
        let mut f = server_with_owner(&name, "").unwrap();
        assert!(server(&name).is_err());
        let client_key = key.clone();
        let child =
            thread::spawn(move || poll_main(&name, &client_key, "local", Activity::Idle, 1));
        let start = Instant::now();
        let mut hub = Hub::default();
        while !child.is_finished() && start.elapsed() < Duration::from_secs(2) {
            hub.poll(&mut f, &key);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(child.join().unwrap().unwrap()["action"], "sameSession");
    }

    #[test]
    fn discovery_requires_approval_and_matches_nonce() {
        let key = random();
        let nonce = random();
        let other_nonce = random();
        let mut hub = Hub::default();

        assert_eq!(
            hub.discovery_reply(1, 1, &json!({"kind":"probe"}), &key),
            json!({"status":"available","sameSession":true})
        );
        assert_eq!(
            hub.discovery_reply(1, 2, &json!({"kind":"probe"}), &key),
            json!({"status":"available","sameSession":false})
        );
        assert_eq!(
            hub.discovery_reply(1, 1, &json!({"kind":"join","nonce":nonce}), &key)["status"],
            "sameSession"
        );
        let reply = hub.discovery_reply(
            1,
            2,
            &json!({"kind":"join","nonce":nonce,"name":"BeeAlt"}),
            &key,
        );
        assert_eq!(reply["status"], "pending");
        assert!(reply["key"].is_null());
        assert_eq!(hub.snapshot()["pending"][0]["id"], "2");
        assert_eq!(hub.snapshot()["pending"][0]["name"], "BeeAlt · 2");

        hub.pending.get_mut(&2).unwrap().approved = true;
        assert_eq!(
            hub.discovery_reply(1, 2, &json!({"kind":"status","nonce":other_nonce}), &key)
                ["status"],
            "denied"
        );
        let approved = hub.discovery_reply(1, 2, &json!({"kind":"status","nonce":nonce}), &key);
        assert_eq!(approved["status"], "approved");
        assert_eq!(approved["key"], key);
        assert!(hub.pending.is_empty());
        assert_eq!(
            hub.discovery_reply(1, 2, &json!({"kind":"status","nonce":nonce}), &key)["status"],
            "denied"
        );
    }
}
