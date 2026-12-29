use super::*;
use std::sync::Weak;

pub(super) struct Scope {
    op: String,
    hosts: Vec<(String, Weak<Shared>)>,
    // Nessuna scadenza temporale: il gruppo e la scheda devono comunque esistere.
    pub(super) until: Option<Instant>,
    limit: Option<u64>,
}
impl Scope {
    pub(super) fn new(op: &str, hosts: &[&Peer], choice: &str, limit: Option<u64>) -> Self {
        let until = match (choice, limit) {
            ("group", None) => None,
            _ => {
                let seconds = choice.parse::<u64>().unwrap_or(0).min(limit.unwrap_or(3600)).min(3600);
                Some(Instant::now() + Duration::from_secs(seconds))
            }
        };
        Self {
            op: op.into(),
            hosts: hosts
                .iter()
                .map(|p| (p.name.clone(), Arc::downgrade(&p.shared)))
                .collect(),
            until,
            limit,
        }
    }
    pub(super) fn live(&self) -> bool {
        self.until.is_none_or(|end| Instant::now() < end)
    }
    pub(super) fn valid(&self, limit: Option<u64>) -> bool {
        self.limit == limit && self.live()
    }
    pub(super) fn allows(&self, op: &str, hosts: &[&Peer], limit: Option<u64>) -> bool {
        self.op == op
            && self.valid(limit)
            && hosts.iter().all(|p| {
                self.hosts.iter().any(|(name, session)| {
                    name == &p.name && session.ptr_eq(&Arc::downgrade(&p.shared))
                })
            })
    }
}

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
        let mut items = vec![("0".into(), tr("Solo questa volta").into())];
        let max = self.consent_seconds.unwrap_or(3600).min(3600);
        for seconds in [60, 300, 900, 3600].into_iter().filter(|s| *s < max).chain([max]).filter(|s| *s > 0) {
            let label = if seconds % 60 == 0 { format!("{} min", seconds / 60) } else { format!("{seconds} s") };
            items.push((seconds.to_string(), label));
        }
        if self.consent_seconds.is_none() {
            items.push(("group".into(), tr("Fino alla chiusura del gruppo o alla revoca").into()));
        }
        items
    }

    pub(super) fn load() -> Result<Self, String> {
        let mut policy: Self = match std::fs::read(crate::store::dir().join("agents/policy.json")) {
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
                "read" | "send" => "screen",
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
    static IDS: OnceLock<Mutex<Vec<(Weak<Shared>, u64)>>> = OnceLock::new();
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let mut ids = lock(IDS.get_or_init(Default::default));
    ids.retain(|(s, _)| s.strong_count() > 0);
    let weak = Arc::downgrade(&peer.shared);
    if let Some((_, id)) = ids.iter().find(|(s, _)| s.ptr_eq(&weak)) {
        return *id;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    ids.push((weak, id));
    id
}

pub(super) fn audit_event(row: &Value, who: &str, op: &str, consent: &str) -> Value {
    json!({"time_ms":now(),"id":row["id"],"agent_claim":who,"host":row["name"],"console":row["console"],"action":op,"consent":consent,"status":row["status"],"exit_code":row["exit_code"]})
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

pub(super) fn audit(events: Vec<Value>) -> Result<(), String> {
    static WRITE: Mutex<()> = Mutex::new(());
    let _guard = lock(&WRITE);
    append_audit(&crate::store::dir().join("agents/audit.json"), events)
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
    let Targets { to, slots, mut out } = targets(s, &q.on)?;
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
    if q.op == "link" {
        return Ok(json!(tied(&q).await));
    }
    if !matches!(q.op.as_str(), "list" | "read" | "send" | "run" | "propose")
        || !matches!(q.filter.as_str(), "" | "all" | "errors" | "differences")
    {
        return Err("Unknown operation or filter".into());
    }
    // Dopo un blocco globale non ripristinare i consensi al primo sblocco.
    let policy = Policy::load().inspect_err(|_| revoke_group(""))?;
    if q.on.len() > 128 {
        return Err("Too many targets".into());
    }
    let start = now();
    let (s, epoch) = admit(&q, &policy).await?;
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
    let mut result = perform(&q, &s, epoch, &policy).await?;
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
    if policy.audit {
        audit(
            rows.iter()
                .map(|row| {
                    let mut event = audit_event(row, &who, &q.op, consent);
                    event["host"] = json!(policy.redact(row["name"].as_str().unwrap_or_default()));
                    event
                })
                .collect(),
        )?;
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
        if !s
            .me
            .confirm_command(
                tr("Anteprima: il filtro può non rilevare tutti i segreti"),
                preview(&plain(&result)),
                tr("Consenti"),
            )
            .await
        {
            return Err("Output withheld by user; do not repeat the action".into());
        }
        current(&lock(board()), &q.token, epoch)?;
    }
    Ok(result)
}
