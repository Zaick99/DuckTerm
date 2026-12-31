use super::*;
use std::path::Path;
use std::sync::Weak;

/// La risposta di chi usa l'app, per tutto un gruppo.
pub(super) struct Consent {
    pub(super) group: String,
    pub(super) grant: Grant,
    /// Senza, finché la scheda resta nel gruppo.
    pub(super) until: Option<Instant>,
    pub(super) proposals_only: bool,
    /// Solo queste console; senza, tutto il gruppo e ciò che ci arriva dopo.
    pub(super) only: Option<Vec<Weak<Shared>>>,
    /// Le console che chi ha detto sì ha visto, o in cui gli si è detto che valeva anche lì.
    pub(super) told: Vec<Weak<Shared>>,
    limit: Option<u64>,
}

impl Consent {
    /// `choice` è una delle chiavi di `Policy::durations`; nessuna: un no.
    pub(super) fn new(group: &str, choice: Option<&str>, policy: &Policy) -> Self {
        let limit = policy.consent_seconds;
        let until = match (choice, limit) {
            (None, _) | (Some("group"), None) => None,
            (Some(c), _) => {
                let seconds = c.parse::<u64>().unwrap_or(0).min(limit.unwrap_or(LONGEST)).min(LONGEST);
                Some(Instant::now() + Duration::from_secs(seconds))
            }
        };
        Self { group: group.into(), grant: if choice.is_some() { Grant::Yes } else { Grant::No }, until, limit, only: None, told: vec![], proposals_only: policy.proposals_only }
    }
    /// La stessa scheda ricollegata è la stessa console; una nuova con lo stesso nome no.
    pub(super) fn covers(&self, peer: &Peer) -> bool {
        self.only.as_ref().is_none_or(|all| all.iter().any(|s| std::ptr::eq(s.as_ptr(), Arc::as_ptr(&peer.shared))))
    }
    pub(super) fn live(&self) -> bool {
        self.until.is_none_or(|end| Instant::now() < end)
    }
    pub(super) fn left(&self) -> Option<Duration> {
        self.until.map(|end| end.saturating_duration_since(Instant::now()))
    }
    /// Il sì vale solo per i permessi e il limite mostrati nella domanda.
    pub(super) fn valid(&self, policy: &Policy) -> bool {
        self.grant == Grant::Yes && self.limit == policy.consent_seconds && self.proposals_only == policy.proposals_only && self.live()
    }
}

/// La durata più lunga fra quelle a tempo.
const LONGEST: u64 = 3600;

/// Local operator settings: agents/policy.json, never supplied in tool arguments.
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Policy {
    pub lines: usize,
    pub sessions: usize,
    pub exclude: Vec<String>,
    pub mask: Vec<String>,
    pub preview: bool,
    pub audit: bool,
    pub blocked: bool,
    pub proposals_only: bool,
    // Un limite esplicito, anche zero, esclude il consenso per tutta la sessione.
    #[serde(deserialize_with = "consent_limit")]
    pub consent_seconds: Option<u64>,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            lines: 200,
            sessions: 16,
            exclude: vec![],
            mask: vec![],
            preview: false,
            audit: false,
            blocked: false,
            proposals_only: false,
            consent_seconds: None,
        }
    }
}
// Come per gli altri limiti, null non è una configurazione valida.
fn consent_limit<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    u64::deserialize(d).map(Some)
}

impl Policy {
    pub(super) fn durations(&self) -> Vec<(String, String)> {
        let mut items: Vec<(String, String)> = vec![];
        match self.consent_seconds {
            None => items.push(("group".into(), tr("Finché resta nel gruppo").into())),
            Some(0) => items.push(("0".into(), tr("Solo questa volta").into())),
            Some(_) => {}
        }
        let max = self.consent_seconds.unwrap_or(LONGEST).min(LONGEST);
        for seconds in [300, 900, 1800, 3600].into_iter().filter(|s| *s < max).chain([max]).filter(|s| *s > 0) {
            let label = if seconds % 60 == 0 { tf!("Per {} minuti", seconds / 60) } else { tf!("Per {} secondi", seconds) };
            items.push((seconds.to_string(), label));
        }
        items
    }

    pub(super) fn load() -> Result<Self, String> {
        Self::load_from(&crate::store::dir().join("agents"))
    }

    fn load_from(dir: &Path) -> Result<Self, String> {
        let mut policy: Self = match std::fs::read(dir.join("policy.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "Invalid agent policy")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(_) => return Err("Cannot read agent policy".into()),
        };
        policy.lines = policy.lines.min(2000);
        policy.sessions = policy.sessions.min(128);
        if policy.blocked || policy.lines == 0 || policy.sessions == 0 {
            return Err("Agent access blocked".into());
        }
        Ok(policy)
    }
    pub(super) fn redact(&self, text: &str) -> String {
        let mut private = false;
        text.split('\n')
            .map(|line| {
                let lower = line.to_ascii_lowercase();
                private |= lower.contains("-----begin") && lower.contains("private key");
                let hide = private
                    || [
                        "token",
                        "password",
                        "passwd",
                        "secret",
                        "api_key",
                        "apikey",
                        "api-key",
                        "authorization:",
                        "bearer ",
                        "cookie:",
                        "private key",
                        "duckterm_agent",
                    ]
                    .iter()
                    .any(|k| lower.contains(k));
                if lower.contains("-----end") && lower.contains("private key") {
                    private = false;
                }
                if hide {
                    return "[redacted]".to_owned();
                }
                self.mask
                    .iter()
                    .filter(|s| !s.is_empty())
                    .fold(line.to_owned(), |v, k| v.replace(k, "[redacted]"))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub(super) fn protect(rows: &mut [Value], policy: &Policy, op: &str) {
    for row in rows {
        let mut truncated = row["truncated"] == true;
        for field in ["output", "screen"] {
            if let Some(raw) = row[field].as_str() {
                let clean = policy.redact(raw);
                let skip = clean.lines().count().saturating_sub(policy.lines);
                truncated |= skip > 0 || clean.chars().nth(MOST).is_some();
                let clean = if skip == 0 {
                    clean
                } else {
                    clean.lines().skip(skip).collect::<Vec<_>>().join("\n")
                };
                row[field] = json!(trim(clean));
                row["untrusted_data"] = json!(true);
            }
        }
        row["truncated"] = json!(truncated);
        if row["source"].is_null() {
            row["source"] = json!(match op {
                "read" | "send" | "ask" => "screen",
                "run" => "capture",
                _ => "local",
            });
        }
    }
}

pub(super) fn now() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

/// Session identity without exposing the token, pointer or terminal contents.
pub(super) fn console(peer: &Peer) -> u64 {
    tab_id(&peer.shared)
}

fn tab_id(shared: &Arc<Shared>) -> u64 {
    static IDS: OnceLock<Mutex<Vec<(Weak<Shared>, u64)>>> = OnceLock::new();
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let mut ids = lock(IDS.get_or_init(Default::default));
    ids.retain(|(s, _)| s.strong_count() > 0);
    let weak = Arc::downgrade(shared);
    if let Some((_, id)) = ids.iter().find(|(s, _)| s.ptr_eq(&weak)) {
        return *id;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    ids.push((weak, id));
    id
}

pub(super) fn audit_event(row: &Value, who: &str, op: &str, consent: &str) -> Value {
    // Il vecchio audit opzionale ammette solo identificatori brevi, mai righe di shell.
    let who = if who.len() <= 16 && who.bytes().all(|c| c.is_ascii_alphabetic()) { who } else { "agent" };
    json!({"time_ms":now(),"id":row["id"],"agent_claim":who,"host":row["console"],"console":row["console"],"action":op,"consent":consent,"status":row["status"],"exit_code":row["exit_code"]})
}

#[cfg(test)]
#[test]
fn private_audit_rotates() {
    let path = std::env::temp_dir().join(format!("audit-{}-{}.json", std::process::id(), now()));
    append_audit(&path, (0..1000).map(|id| json!({"id":id})).collect()).unwrap();
    append_audit(&path, vec![json!({"id":1000})]).unwrap();
    let log: Vec<Value> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!((log.len(), log[0]["id"].as_u64()), (1000, Some(1)));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    std::fs::remove_file(path).unwrap();
}

fn audit(dir: &Path, events: Vec<Value>) -> Result<(), String> {
    static WRITE: Mutex<()> = Mutex::new(());
    let _guard = lock(&WRITE);
    append_audit(&dir.join("audit.json"), events)
}

fn append_audit(path: &std::path::Path, events: Vec<Value>) -> Result<(), String> {
    if let Ok(meta) = path.symlink_metadata() {
        if !meta.is_file() || meta.len() > 8 * 1024 * 1024 {
            return Err("Invalid agent audit file".into());
        }
    }
    let mut log: Vec<Value> = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "Invalid agent audit file")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(_) => return Err("Cannot read agent audit".into()),
    };
    log.extend(events);
    log.drain(..log.len().saturating_sub(1000));
    crate::vault::write_atomic(
        path,
        &serde_json::to_vec(&log).map_err(|_| "Cannot encode audit")?,
    )
    .map_err(|_| "Cannot save audit; do not retry an action automatically".into())
}

pub(super) async fn propose(q: &Request, s: &Seat, epoch: u64) -> Result<Value, String> {
    let Targets { to, slots, mut out } = targets(s, &q.on, "propose")?;
    if q.text.trim().is_empty()
        || q.text.chars().any(char::is_control)
        || q.text.len() > 4096
        || to.is_empty()
    {
        return Err("Expected one draft line and valid hosts".into());
    }
    let names = to
        .iter()
        .map(|p| preview(&p.name))
        .collect::<Vec<_>>()
        .join(", ");
    let title = tr("Proposta senza invio");
    let draft = tf!(
        "Gruppo {} · {}\n{}",
        preview(&s.group),
        names,
        preview(&q.text)
    );
    let answer =
        s.me.ask(
            title,
            draft,
            vec![(tr("Modifica facoltativa").into(), true)],
            tr("Rivedi"),
            false,
        )
        .await;
    current(&lock(board()), &q.token, epoch)?;
    let status = match answer {
        None => "discarded",
        Some(v) => match v.first().filter(|v| !v.is_empty() && *v != &q.text) {
            Some(edit) => {
                let diff = format!("− {}\n+ {}", preview(&q.text), preview(edit));
                if s.me
                    .confirm_command(title, diff, tr("Conferma senza inviare"))
                    .await
                {
                    "edited; not sent"
                } else {
                    "discarded"
                }
            }
            None => "reviewed; not sent",
        },
    };
    for (i, p) in slots.into_iter().zip(to) {
        if !still(&q.token, epoch, &p, false) {
            return Err(GONE.into());
        }
        out[i]["status"] = json!(status);
    }
    Ok(Value::Array(out))
}

pub(super) async fn act(q: Request) -> Result<Value, String> {
    act_in(q, &crate::store::dir().join("agents")).await
}

pub(super) async fn act_in(q: Request, dir: &Path) -> Result<Value, String> {
    if !matches!(q.op.as_str(), "list" | "read" | "send" | "run" | "propose" | "ask" | "link")
        || !matches!(q.filter.as_str(), "" | "all" | "errors" | "differences")
    {
        return Err("Unknown operation or filter".into());
    }
    if q.op == "link" {
        let linked = tied(&q).await;
        let tab = lock(board()).seats.get(&q.token).map(|s| tab_id(&s.me));
        if let Some(tab) = tab {
            let status = if linked { "done" } else { "denied" };
            journal::record(dir, vec![journal::Event::new(&q.text, tab, "link", None, &json!({"status":status}))]);
        }
        return Ok(json!(linked));
    }
    let (tab, targets) = {
        let b = lock(board());
        let seat = b.seats.get(&q.token).ok_or("This terminal tab is no longer open in DuckTerm.")?;
        let targets: Vec<String> = seat.peers.iter().filter(|p| q.on.contains(&p.name)).map(|p| p.name.clone()).collect();
        (tab_id(&seat.me), targets)
    };
    let mut events = Vec::new();
    let result = dispatch(&q, tab, &mut events, dir).await;
    if events.is_empty() {
        let row = json!({"status": if result.is_ok() { "done" } else { "denied" }});
        let policy = Policy::load_from(dir).unwrap_or_default();
        let mut to: Vec<_> = targets.iter().map(|n| Some(policy.redact(n))).collect();
        if to.is_empty() {
            to.push(None);
        }
        events.extend(to.into_iter().map(|to| journal::Event::new(&q.who, tab, &q.op, to, &row)));
    }
    journal::record(dir, events);
    result
}

async fn dispatch(q: &Request, tab: u64, events: &mut Vec<journal::Event>, dir: &Path) -> Result<Value, String> {
    // Dopo un blocco globale non ripristinare i consensi al primo sblocco.
    let policy = Policy::load_from(dir).inspect_err(|_| revoke_group(""))?;
    if q.on.len() > 128 {
        return Err("Too many targets".into());
    }
    let start = now();
    let (s, permit) = admit(q, &policy).await?;
    let epoch = permit.epoch;
    let consent = if s.reach == Reach::Ask {
        "operator"
    } else {
        "group policy"
    };
    let who = policy.redact(
        &q.who
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect::<String>(),
    );
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = format!("{start}-{}", SERIAL.fetch_add(1, Ordering::Relaxed));
    let mut result = perform(q, &s, permit, &policy).await?;
    if current(&lock(board()), &q.token, epoch).is_err() {
        return Err("access ended; do not retry an action automatically".into());
    }
    let end = now();
    let Some(rows) = result.as_array_mut() else {
        return Ok(result);
    };
    protect(rows, &policy, &q.op);
    for row in rows.iter_mut() {
        row["id"] = json!(id);
        row["start_ms"] = json!(start);
        row["end_ms"] = json!(end);
        if let Some(peer) = s.peers.iter().find(|p| row["name"] == p.name) {
            row["console"] = json!(console(peer));
        }
    }
    // Prima dei filtri: l'operazione è già avvenuta anche se l'output non viene mostrato.
    events.extend(rows.iter().map(|row| journal::Event::new(&who, tab, &q.op, row["name"].as_str().map(|n| policy.redact(n)), row)));
    if policy.audit {
        audit(dir, rows.iter().map(|row| audit_event(row, &who, &q.op, consent)).collect())?;
    }
    match q.filter.as_str() {
        "errors" => rows.retain(|v| {
            !matches!(v["status"].as_str(), Some("done" | "connected"))
                || v["exit_code"].as_i64().is_some_and(|n| n != 0)
                || v["text_evidence"] == "possible error"
        }),
        "differences" if !rows.is_empty() => {
            let first = rows[0].clone();
            rows.retain(|v| {
                ["status", "exit_code", "output", "screen", "truncated"]
                    .iter()
                    .any(|k| v[*k] != first[*k])
            });
        }
        _ => {}
    }
    if policy.preview && rows.iter().any(|v| v["untrusted_data"] == true) {
        let ask = s.me.confirm_command(
            tr("Anteprima: il filtro può non rilevare tutti i segreti"),
            preview(&plain(&result)),
            tr("Consenti"),
        );
        if !permit.prompt(&q.token, ask).await? {
            return Err("Output withheld by user; do not repeat the action".into());
        }
    }
    Ok(result)
}
