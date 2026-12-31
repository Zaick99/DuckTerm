//! Il registro non accetta testo libero: richieste e risposte possono contenere segreti. L'unica scritta è
//! il nome della connessione, che viene da ciò che si è salvato e mai dal titolo che dà il programma.
use super::*;
use std::path::{Path, PathBuf};

const LIMIT: usize = 1000;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum Agent {
    Known(Name),
    Tab(u64),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) enum Name {
    Claude,
    Codex,
    Gemini,
    Hermes,
    OpenCode,
    Goose,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Operation {
    List,
    Run,
    Send,
    Read,
    Ask,
    Propose,
    Link,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Outcome {
    Done,
    Sent,
    Busy,
    Denied,
    Failed,
    Pending,
    Discarded,
    Reviewed,
    Edited,
    Missing,
    Skipped,
    Interrupted,
    Unverified,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Event {
    pub time_ms: u64,
    pub agent: Agent,
    pub destination: Option<String>,
    pub operation: Operation,
    pub outcome: Outcome,
}

impl Event {
    pub(super) fn new(who: &str, tab: u64, op: &str, to: Option<String>, row: &Value) -> Self {
        // Ognuno si presenta a modo suo: `claude-code`, `codex-mcp-client`, `gemini-cli`.
        let said = who.to_ascii_lowercase();
        let known = [
            ("claude", Name::Claude),
            ("codex", Name::Codex),
            ("gemini", Name::Gemini),
            ("hermes", Name::Hermes),
            ("opencode", Name::OpenCode),
            ("goose", Name::Goose),
        ];
        let agent = known.iter().find(|(n, _)| said.contains(n)).map_or(Agent::Tab(tab), |(_, n)| Agent::Known(*n));
        let operation = match op {
            "list" => Operation::List,
            "link" => Operation::Link,
            "read" => Operation::Read,
            "send" => Operation::Send,
            "run" => Operation::Run,
            "ask" => Operation::Ask,
            "propose" => Operation::Propose,
            _ => unreachable!("validated operation"),
        };
        let outcome = match row["status"].as_str().unwrap_or_default() {
            "done" if row["exit_code"].as_i64().is_some_and(|c| c != 0) => Outcome::Failed,
            // Il comando è finito, ma la shell non ha detto come.
            "done" if op == "run" && row["exit_code"].is_null() => Outcome::Unverified,
            "done" | "connected" => Outcome::Done,
            "sent" => Outcome::Sent,
            "discarded" => Outcome::Discarded,
            "reviewed; not sent" => Outcome::Reviewed,
            "edited; not sent" => Outcome::Edited,
            "not found" => Outcome::Missing,
            "duplicate: skipped" => Outcome::Skipped,
            "denied" => Outcome::Denied,
            s if s.starts_with("busy:") => Outcome::Busy,
            s if s.starts_with("idle:") => Outcome::Done,
            s if s.starts_with("still ") || s.starts_with("waiting for input") => Outcome::Pending,
            s if s.contains("access ended") || s.starts_with("interrupted") => Outcome::Interrupted,
            _ => Outcome::Failed,
        };
        Self {
            time_ms: now() as u64,
            agent,
            destination: to.map(|n| n.chars().filter(|c| !c.is_control()).take(80).collect()),
            operation,
            outcome,
        }
    }
}

fn path() -> PathBuf {
    crate::store::dir().join("agents/journal.json")
}

fn load(path: &Path) -> std::io::Result<Vec<Event>> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
        Ok(m) if !m.is_file() || m.len() > 512 * 1024 => {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        _ => {}
    }
    let mut rows: Vec<Event> = serde_json::from_slice(&std::fs::read(path)?)?;
    rows.drain(..rows.len().saturating_sub(LIMIT));
    Ok(rows)
}

fn append(path: &Path, events: Vec<Event>) -> std::io::Result<()> {
    static WRITE: Mutex<()> = Mutex::new(());
    let _guard = lock(&WRITE);
    let mut rows = load(path)?;
    rows.extend(events);
    rows.drain(..rows.len().saturating_sub(LIMIT));
    crate::vault::write_atomic(path, &serde_json::to_vec(&rows)?)
}

static FAILED: AtomicBool = AtomicBool::new(false);

pub(super) fn record(dir: &Path, events: Vec<Event>) {
    if append(&dir.join("journal.json"), events).is_err() {
        FAILED.store(true, Ordering::Relaxed);
    }
}

pub(crate) fn snapshot() -> std::io::Result<Vec<Event>> {
    load(&path())
}
pub(crate) fn failed() -> bool {
    FAILED.load(Ordering::Relaxed)
}

pub(crate) fn export(rows: &[Event]) -> std::io::Result<PathBuf> {
    export_to(&crate::store::dir().join("agents"), rows)
}

fn export_to(dir: &Path, rows: &[Event]) -> std::io::Result<PathBuf> {
    let file = dir.join(format!("DuckTerm-agents-{}.json", now()));
    crate::vault::write_atomic(&file, &serde_json::to_vec_pretty(rows)?)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_only_even_with_untrusted_fields() {
        let row = json!({"name":"TOKEN=sentinel", "screen":"sentinel", "output":"sentinel", "status":"echo sentinel", "console":7});
        let event = Event::new("echo sentinel", 3, "run", Some("web\n1".into()), &row);
        let value = serde_json::to_value(event).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 5);
        assert_eq!(value["destination"], "web1");
        assert!(!value.to_string().contains("sentinel"));
        let mut bad = value;
        bad["outcome"] = json!("sentinel");
        assert!(serde_json::from_value::<Event>(bad).is_err());
    }

    #[test]
    fn names_agents_and_never_calls_an_unknown_result_a_success() {
        for (who, name) in [("claude-code", "Claude"), ("codex-mcp-client", "Codex"), ("gemini-cli-mcp-client", "Gemini"), ("Hermes Agent", "Hermes")] {
            let e = Event::new(who, 1, "list", None, &json!({"status":"done"}));
            assert_eq!(serde_json::to_value(e).unwrap()["agent"], name);
        }
        let run = |code: Value| serde_json::to_value(Event::new("x", 1, "run", None, &json!({"status":"done","exit_code":code}))).unwrap()["outcome"].clone();
        assert_eq!([run(json!(0)), run(json!(1)), run(Value::Null)], ["done", "failed", "unverified"]);
    }

    #[test]
    fn bounded_after_reopen() {
        let path =
            std::env::temp_dir().join(format!("journal-{}-{}.json", std::process::id(), now()));
        let event = Event::new(
            "Codex",
            1,
            "read",
            Some("db".into()),
            &json!({"status":"connected","console":2}),
        );
        append(&path, vec![event; LIMIT]).unwrap();
        append(
            &path,
            vec![Event::new(
                "",
                4,
                "send",
                Some("web".into()),
                &json!({"status":"sent","console":3}),
            )],
        )
        .unwrap();
        let rows = load(&path).unwrap();
        assert_eq!(rows.len(), LIMIT);
        assert_eq!(rows.last().unwrap().destination.as_deref(), Some("web"));
        let dir = path.with_extension("export");
        let exported = export_to(&dir, &rows).unwrap();
        let data: Vec<Value> = serde_json::from_slice(&std::fs::read(exported).unwrap()).unwrap();
        assert_eq!(data.len(), LIMIT);
        assert!(data.iter().all(|e| e.as_object().unwrap().len() == 5));
        assert_eq!(data[0]["agent"], "Codex");
        assert_eq!(data[0]["operation"], "read");
        assert_eq!(data[0]["outcome"], "done");
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_file(path).unwrap();
    }
}
