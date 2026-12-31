//! Contro un vero `sshd`, avviato qui su porte libere. Senza `sshd` i test si saltano.
#![cfg(unix)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use duckterm::model::{Forward, ForwardKind, Kind, Profile, Step};
use duckterm::session::Session;
use duckterm::term::Status;

#[path = "common/mod.rs"]
mod common;
use common::*;

#[test]
fn shell_is_post_quantum_and_host_is_remembered() {
    let Some(srv) = server("shell", "") else { return };
    let mut p = profile(&srv);
    p.steps = vec![Step { expect: String::new(), send: "echo du$((40+2))ck".into() }];
    let s = open(p.clone(), vec![]);
    assert_eq!(until(&s, yes, is_open), ["Host mai visto"]);
    until(&s, yes, |s| screen(s).contains("du42ck"));
    let k = s.shared.kex().unwrap();
    assert!(k.post_quantum, "{}", k.name);
    s.shared.input(*b"exit\r");
    until(&s, yes, |s| s.shared.status() == Status::Closed(None));
    let again = open(p, vec![]);
    assert!(until(&again, yes, is_open).is_empty());
}

#[test]
fn changed_host_key_blocks() {
    let Some(srv) = server("changed", "") else { return };
    duckterm::store::trust_host("127.0.0.1", srv.port, "SHA256:altra").unwrap();
    let s = open(profile(&srv), vec![]);
    let seen = until(&s, |_| None, |s| failed(s).is_some());
    assert_eq!(seen, ["La chiave dell'host è cambiata"]);
    assert!(failed(&s).unwrap().contains("non accettata"), "{:?}", failed(&s));
}

#[test]
fn classic_server_works_unless_pq_is_required() {
    let Some(srv) = server("classic", "KexAlgorithms curve25519-sha256") else { return };
    let mut p = profile(&srv);
    let s = open(p.clone(), vec![]);
    until(&s, yes, is_open);
    assert!(!s.shared.kex().unwrap().post_quantum);
    p.pq_only = true;
    let s = open(p, vec![]);
    until(&s, yes, |s| failed(s).is_some());
    assert!(failed(&s).unwrap().contains("post-quantum"), "{:?}", failed(&s));
}

#[test]
fn locked_key_asks_for_the_passphrase() {
    let Some(srv) = server("locked", "") else { return };
    let mut p = profile(&srv);
    // Il testo incollato vale quanto il percorso.
    p.key = std::fs::read_to_string(srv.dir.join("locked")).unwrap();
    let s = open(p, vec![]);
    let seen = until(&s, |t| Some(if t == "Chiave protetta" { vec!["papera".into()] } else { vec![] }), is_open);
    assert_eq!(seen, ["Host mai visto", "Chiave protetta"]);
}

// HOME e agente sono globali: soltanto il processo figlio vede le chiavi di prova.
#[test]
fn openssh_isolated() {
    use std::fs;
    if std::env::var_os("DUCKTERM_SSH_CHILD").is_none() {
        let home = std::env::temp_dir().join(format!("duckterm-openssh-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "openssh_isolated", "--nocapture"])
            .env("DUCKTERM_SSH_CHILD", "1")
            .env("HOME", &home)
            .env_remove("SSH_AUTH_SOCK")
            .status()
            .unwrap();
        fs::remove_dir_all(home).unwrap();
        assert!(status.success());
        return;
    }
    let Some(mut srv) = server("openssh", "") else {
        return;
    };
    let dir = PathBuf::from(std::env::var_os("HOME").unwrap()).join(".ssh");
    fs::create_dir(&dir).unwrap();
    fs::copy(srv.dir.join("locked"), dir.join("id_ed25519")).unwrap();
    let hosts = dir.join("known_hosts");
    let host = fs::read_to_string(srv.dir.join("host.pub")).unwrap();
    fs::write(&hosts, format!("[127.0.0.1]:{} {host}", srv.port)).unwrap();
    assert!(Command::new("ssh-keygen").args(["-q", "-H", "-f"]).arg(&hosts).status().unwrap().success());
    let hashed = fs::read_to_string(&hosts).unwrap();
    assert!(hashed.starts_with("|1|"));
    let mut p = profile(&srv);
    p.auth = duckterm::model::Auth::Auto;
    p.key.clear();
    p.reuse = false;
    let s = open(p.clone(), vec![]);
    let tries = std::cell::Cell::new(0);
    let seen = until(
        &s,
        |title| {
            assert_eq!(title, "Chiave protetta");
            tries.set(tries.get() + 1);
            Some(vec![if tries.get() == 3 { "papera" } else { "no" }.into()])
        },
        is_open,
    );
    assert_eq!(seen.len(), 3);
    assert_eq!(fs::read_to_string(&hosts).unwrap(), hashed);
    let cancelled = open(p.clone(), vec![]);
    assert_eq!(until(&cancelled, |_| None, |s| failed(s).is_some()), ["Chiave protetta"]);
    assert!(failed(&cancelled).unwrap().contains("annullato"));
    fs::write(&hosts, format!("{hashed}@revoked\t{hashed}")).unwrap();
    let revoked = open(p, vec![]);
    assert!(until(&revoked, |_| None, |s| failed(s).is_some()).is_empty());
    assert!(failed(&revoked).unwrap().contains("revocata"), "{:?}", failed(&revoked));

    // Lo stesso server deve ora provare il possesso della chiave certificata.
    srv.child.kill().unwrap();
    srv.child.wait().unwrap();
    keygen(&srv.dir.join("ca"), "");
    let ca = fs::read_to_string(srv.dir.join("ca.pub")).unwrap();
    assert!(Command::new("ssh-keygen").current_dir(&srv.dir)
        .args(["-q", "-s", "ca", "-I", "test", "-h", "-n", "127.0.0.1", "-V", "-1m:+1h", "host.pub"]).status().unwrap().success());
    let config = srv.dir.join("conf");
    let mut conf = fs::OpenOptions::new().append(true).open(&config).unwrap();
    writeln!(conf, "HostCertificate {}", srv.dir.join("host-cert.pub").display()).unwrap();
    srv.child = Command::new(SSHD).args(["-D", "-f"]).arg(config).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while std::net::TcpStream::connect(("127.0.0.1", srv.port)).is_err() {
        assert!(Instant::now() < deadline && srv.child.try_wait().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(10));
    }
    let authority = format!("@cert-authority [127.0.0.1]:{} {ca}", srv.port);
    fs::write(&hosts, &authority).unwrap();
    let mut p = profile(&srv);
    p.reuse = false;
    let certified = open(p.clone(), vec![]);
    assert!(until(&certified, |_| None, is_open).is_empty());
    fs::write(&hosts, format!("{authority}@revoked * {ca}")).unwrap();
    let revoked = open(p, vec![]);
    assert!(until(&revoked, |_| None, |s| failed(s).is_some()).is_empty());
    assert!(failed(&revoked).unwrap().contains("revocata"), "{:?}", failed(&revoked));
}

#[test]
fn forwards_through_a_jump() {
    let Some(srv) = server("fwd", "") else { return };
    let Some(hop) = server("hop", "") else { return };
    let echo = echo_server();
    let (local, socks, remote) = (free_port(), free_port(), free_port());
    let f = |kind, port| Forward { kind, port, target_port: echo, ..Default::default() };
    let mut p = profile(&srv);
    p.forwards = vec![f(ForwardKind::Local, local), f(ForwardKind::Dynamic, socks), f(ForwardKind::Remote, remote)];
    let s = open(p, vec![profile(&hop)]);
    assert_eq!(until(&s, yes, is_open).len(), 2, "due host, due impronte");
    bounce(dial(local));
    bounce(dial(remote));
    let mut c = dial(socks);
    c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    c.write_all(&[5, 1, 0]).unwrap();
    let mut b = [0; 2];
    c.read_exact(&mut b).unwrap();
    assert_eq!(b, [5, 0]);
    let mut r = vec![5, 1, 0, 3, 9];
    r.extend(b"localhost");
    r.extend(echo.to_be_bytes());
    c.write_all(&r).unwrap();
    let mut b = [0; 10];
    c.read_exact(&mut b).unwrap();
    assert_eq!(b[1], 0);
    bounce(c);
}

/// Un incolla molto più grande della finestra SSH, mentre il server risponde con altrettanto.
#[test]
fn huge_paste_does_not_deadlock() {
    let Some(srv) = server("paste", "") else { return };
    let mut p = profile(&srv);
    p.steps = vec![Step { expect: String::new(), send: "stty raw -echo; echo pron''to; head -c 8000000 | tee /dev/tty | cksum".into() }];
    let s = open(p, vec![]);
    until(&s, yes, is_open);
    until(&s, yes, |s| screen(s).contains("pronto"));
    s.shared.input(vec![b'x'; 8_000_000]);
    let want = Command::new("sh").args(["-c", "head -c 8000000 /dev/zero | tr '\\0' x | cksum"]).output().unwrap().stdout;
    let want = String::from_utf8(want).unwrap().trim().to_string();
    until(&s, yes, |s| screen(s).contains(&want));
}

fn startup_shell(commands: &str, delay: u16) -> Session {
    let mut p = Profile::of(Kind::Local);
    p.command = "/bin/sh -i".into();
    p.name = "saved-local".into();
    p.env = "PS1=lab~\nENV=".into();
    let mut saved = serde_json::to_value(p).unwrap();
    saved["startup"] = serde_json::json!({"enabled":true,"lines":commands,"prompt":"lab~","delay_ms":delay});
    open(serde_json::from_value(saved).unwrap(), vec![])
}

#[test]
fn automatic_prompt_holds_the_session_until_the_last_command_finishes() {
    let mut p = Profile::of(Kind::Local);
    p.command = "/bin/bash --noprofile --norc -i".into();
    p.env = "PS1=lab$ ".into();
    p.startup.enabled = true;
    p.startup.lines = "printf 'start-%s\\n' running; sleep 1; printf 'end-%s\\n' finished".into();
    let s = open(p, vec![]);
    until(&s, yes, |s| screen(s).contains("start-running"));
    assert!(s.shared.claim().is_none());
    until(&s, yes, |s| screen(s).contains("end-finished") && s.shared.claim().is_some());
}

/// Un prompt che finisce col percorso, come quello di Starship senza simbolo: niente `$`, `%` o `❯`.
#[test]
fn scripts_run_whatever_the_prompt_ends_with() {
    let dir = std::env::temp_dir().join(format!("duck-prompt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(".zshrc"), "print -P '%B%F{blue}benvenuto%f%b 100%%'\nPROMPT='%n@mac %~ '\n").unwrap();
    for (program, command) in [("zsh", "zsh"), ("bash", "/bin/bash --norc -i")] {
        // La bash di macOS è la 3.2: non dice quando aspetta un comando.
        if Command::new(program).arg("--version").output().is_err() || program == "bash" && cfg!(target_os = "macos") {
            eprintln!("{program}: non provata");
            continue;
        }
        let mark = dir.join(format!("{program}-uscita"));
        let mut p = Profile::of(Kind::Local);
        p.command = command.into();
        p.env = format!("ZDOTDIR={}\nHISTFILE=\nPS1=duck@mac \\w ", dir.display());
        p.dressed = false;
        p.startup.enabled = true;
        p.startup.lines = "cd /\nsleep 0.6; echo uno-$((40+2))\necho due-$((40+3))-$PWD".into();
        p.exit_script = format!("echo fatto > {}", mark.display());
        let s = open(p, vec![]);
        until(&s, yes, |s| screen(s).contains("due-43-/") && s.shared.claim().is_some());
        let text = screen(&s);
        assert!(text.find("uno-42").unwrap() < text.find("due-43-/").unwrap(), "{program}: {text}");
        s.disconnect();
        until(&s, yes, |s| s.shared.status() == Status::Closed(None));
        assert!(mark.exists(), "{program}: lo script di uscita non è partito");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn saved_local_startup_runs_once_in_the_same_shell() {
    let s = startup_shell("cd /\r\n\nexport DUCK_TEST=quack\nprintf 'ok=%s:%s\\n' \"$DUCK_TEST\" \"$PWD\"", 350);
    until(&s, yes, |s| screen(s).contains("lab~"));
    assert!(!screen(&s).contains("cd /"));
    until(&s, yes, |s| screen(s).contains("ok=quack:/"));
    s.shared.input(b"echo after=$DUCK_TEST\r".to_vec());
    until(&s, yes, |s| screen(s).contains("after=quack"));
    assert_eq!(screen(&s).matches("ok=quack:/").count(), 1);
}

#[test]
fn local_startup_stops_on_manual_input_or_question() {
    let s = startup_shell("echo must-not-run", 600);
    until(&s, yes, |s| screen(s).contains("lab~"));
    s.shared.input(b"echo manual\r".to_vec());
    let other = startup_shell("printf 'Password: '; read answer\necho must-not-run", 0);
    until(&other, yes, |s| screen(s).trim_end().ends_with("Password:"));
    std::thread::sleep(std::time::Duration::from_millis(850));
    assert!(screen(&s).contains("manual"));
    for t in [&s, &other] { assert!(!screen(t).contains("must-not-run")); }
}

#[test]
fn first_row_shells() {
    for (command, prompt) in [
        ("/bin/bash --noprofile --norc -i", r"\n\nDuck#"),
        ("/bin/bash --noprofile --norc -i", r"\[\e[H\e[2J\]\nDuck#"),
        ("/bin/sh -i", "Duck#"),
    ] {
        let mut p = Profile::of(Kind::Local);
        p.command = command.into();
        // Apple Bash prints a zsh migration notice before PS1. Keep this fixture about blank lines.
        p.env = format!("ENV=\nBASH_SILENCE_DEPRECATION_WARNING=1\nPS1={prompt}");
        let s = open(p, vec![]);
        until(&s, yes, |s| screen(s).contains("Duck#"));
        assert!(screen(&s).starts_with("Duck#"), "{command}: prompt sotto la prima riga");
        s.disconnect();
    }
}

#[test]
fn local_shell() {
    let mut p = Profile::of(Kind::Local);
    p.command = "/bin/sh -c 'echo quack; exit 3'".into();
    let s = open(p, vec![]);
    until(&s, yes, |s| failed(s).is_some());
    assert!(screen(&s).contains("quack"));
    assert_eq!(failed(&s).unwrap(), "Terminato con codice 3");
}

fn lab_shells(n: usize) -> Vec<Session> {
    (0..n)
        .map(|i| {
            let mut p = Profile::of(Kind::Local);
            p.command = format!("/usr/bin/env ROLE={i} PS1=sw# ENV= /bin/sh -i");
            let s = open(p, vec![]);
            until(&s, yes, |s| screen(s).trim_end().ends_with('#'));
            s
        })
        .collect()
}

fn lab_members(shells: &[Session]) -> Vec<duckterm::group::Member<'_>> {
    shells
        .iter()
        .enumerate()
        .map(|(i, s)| duckterm::group::Member {
            tab: i as u64,
            name: i.to_string(),
            s,
            agent: false, asking: false,
        })
        .collect()
}

fn lab_wait(g: &mut duckterm::group::Group, ready: impl Fn(&duckterm::group::Group) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        g.poll();
        if ready(g) {
            return;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn group_distinct_questions_require_selection() {
    let shells = lab_shells(3);
    let members = lab_members(&shells);
    let mut g = duckterm::group::Group::default();
    g.run("case $ROLE in 0) printf 'Password: ';; 1) printf 'Confirm? ';; *) printf 'Name? ';; esac; read x; echo got-$x", &members);
    lab_wait(&mut g, |g| {
        g.runs[0]
            .machines
            .iter()
            .all(|m| matches!(m.state, duckterm::group::State::Waiting(_)))
    });
    assert!(!g.reply("alpha", true));
    assert!(!g.reply("alpha", false));
    let before: Vec<_> = shells.iter().map(|s| s.shared.typed()).collect();
    assert_eq!(g.questions().len(), 3);
    assert!(g.choose_question(1));
    assert!(g.reply("alpha", false));
    until(&shells[1], yes, |s| screen(s).contains("got-alpha"));
    for i in [0, 2] {
        assert_eq!(before[i], shells[i].shared.typed());
    }
}

#[test]
fn group_agents_receive_only_after_opt_in() {
    use duckterm::group::Group;
    let shells = lab_shells(2);
    let mut m = lab_members(&shells);
    m[1].agent = true;
    let mut g = Group::default();
    for (enabled, command) in [(false, "echo first"), (true, "echo second"), (false, "echo third")] {
        if command != "echo first" { g.select_recipient(&m[1], enabled); }
        assert_eq!(g.targets(&m).iter().map(|t| t.selected).collect::<Vec<_>>(), [true, enabled]);
        let before = shells[1].shared.typed();
        g.run(command, &m);
        lab_wait(&mut g, |g| !g.busy());
        assert_eq!(g.runs.last().unwrap().machines.len(), if enabled { 2 } else { 1 });
        assert_eq!(shells[1].shared.typed() > before, enabled);
    }
}

#[test]
fn group_result_prepares_without_sending() {
    use duckterm::group::{Group, Selection, State};
    let shells = lab_shells(12);
    let members = lab_members(&shells);
    let mut g = Group::default();
    g.run(
        "case $ROLE in 0|1) echo 'error: failed';; 2) read x;; *) echo ok;; esac",
        &members,
    );
    g.runs[0].machines[2].deadline = Instant::now();
    lab_wait(&mut g, |g| {
        g.runs[0]
            .machines
            .iter()
            .all(|m| !matches!(m.state, State::Running))
    });
    let before: Vec<_> = shells.iter().map(|s| s.shared.typed()).collect();
    assert_eq!(g.prepare_selection(Selection::Failed, &members), 2);
    assert!(members.iter().all(|m| g.excluded(m.tab, m.agent) == (m.tab >= 2)));
    assert_eq!(
        before,
        shells.iter().map(|s| s.shared.typed()).collect::<Vec<_>>()
    );
}

#[test]
fn group_output_without_status_never_unlocks_next_batch() {
    use duckterm::group::{Group, Procedure};
    let shells = lab_shells(2);
    let members = lab_members(&shells);
    let mut g = Group::default();
    let before = shells[1].shared.typed();
    let plan = Procedure { action: "echo controllo; false".into(), ..Default::default() };
    assert!(g.prepare_plan(&plan, &members));
    assert!(g.advance(&members));
    lab_wait(&mut g, |g| !g.busy());
    assert!(!g.advance(&members));
    assert_eq!(shells[1].shared.typed(), before);
}

#[test]
fn group_batches_stop_before_third() {
    use duckterm::group::{Group, Procedure};
    let shells = lab_shells(20);
    let members = lab_members(&shells);
    let mut g = Group::default();
    let plan = Procedure {
        action: r"if [ $ROLE = 3 ]; then printf 'error: failed\033]133;D;1\007'; else printf 'ok\033]133;D;0\007'; fi".into(),
        sizes: "4,15".into(),
        ..Default::default()
    };
    assert!(g.prepare_plan(&plan, &members));
    let before = shells[5].shared.typed();
    for n in [1, 4] {
        assert!(g.advance(&members));
        lab_wait(&mut g, |g| !g.busy());
        assert_eq!(g.runs.last().unwrap().machines.len(), n);
    }
    assert!(!g.advance(&members));
    assert_eq!(g.untouched().len(), 15);
    assert_eq!(shells[5].shared.typed(), before);
}

#[test]
fn group_uncertain_check_blocks_action() {
    use duckterm::group::{Group, Procedure};
    let shells = lab_shells(1);
    let members = lab_members(&shells);
    let mut g = Group::default();
    let plan = Procedure {
        pre: "read x".into(),
        action: "echo change".into(),
        verify: "echo ok".into(),
        ..Default::default()
    };
    assert!(g.prepare_plan(&plan, &members));
    assert!(g.advance(&members));
    let before = shells[0].shared.typed();
    g.runs[0].machines[0].deadline = Instant::now();
    g.poll();
    assert!(g.observe(0));
    assert_eq!(before, shells[0].shared.typed());
    shells[0].shared.input(*b"late\r");
    lab_wait(&mut g, |g| !g.busy());
    assert!(!g.advance(&members));
    assert!(g.report().contains("read x"));
    assert_eq!(g.runs.len(), 1);
}

#[test]
fn group_procedure_checks_values_and_threshold() {
    use duckterm::group::{Group, Procedure};
    let shells = lab_shells(1);
    let members = lab_members(&shells);
    let mut g = Group::default();
    let mut plan = Procedure {
        pre: "echo {word}".into(),
        action: r"printf 'action-{n}\033]133;D;0\007'".into(),
        verify: "echo different".into(),
        word: "a;b".into(), number: 7, expected: "OK".into(),
        ..Default::default()
    };
    assert!(!g.prepare_plan(&plan, &members));
    plan.word = "OK".into();
    assert!(g.prepare_plan(&plan, &members));
    for cmd in ["echo OK", r"printf 'action-7\033]133;D;0\007'", "echo different"] {
        assert!(g.advance(&members));
        lab_wait(&mut g, |g| !g.busy());
        assert_eq!(g.runs.last().unwrap().command, cmd);
    }
    assert!(g.report().contains(duckterm::lang::tr("Verifica fallita")));
}

#[test]
fn group_unreached_and_different_are_disjoint() {
    use duckterm::group::{Group, Selection};
    let shells = lab_shells(4);
    let members = lab_members(&shells);
    let mut g = Group::default();
    let _claim = shells[3].shared.claim().unwrap();
    g.run("if [ $ROLE = 1 ]; then echo odd; else echo same; fi", &members);
    lab_wait(&mut g, |g| !g.busy());
    assert_eq!(g.prepare_selection(Selection::Unreached, &members), 1);
    assert!(!g.excluded(3, false));
    assert_eq!(g.prepare_selection(Selection::Different, &members), 1);
    assert!(!g.excluded(1, false));
}

#[test]
fn group_prepared_step_rejects_intervening_input() {
    use duckterm::group::{Group, Procedure};
    let shells = lab_shells(1);
    let members = lab_members(&shells);
    let mut g = Group::default();
    let plan = Procedure { action: "echo sample".into(), ..Default::default() };
    assert!(g.prepare_plan(&plan, &members));
    shells[0].shared.input(*b"x");
    assert!(!g.advance(&members));
    assert!(g.runs.is_empty());
}

#[test]
fn group_jump_limit_and_prompt_context() {
    use duckterm::group::{Group, Procedure, State};
    let mut shells = lab_shells(4);
    for s in &mut shells {
        s.profile.jump = "bridge".into();
    }
    shells[0].profile.environment = "production".into();
    shells[0].profile.tags = vec!["critical".into()];
    let members = lab_members(&shells);
    let mut g = Group::default();
    let label = &g.targets(&members)[0].label;
    assert!(label.contains("production") && label.contains("critical"));
    let plan = Procedure { action: r"printf 'ok\033]133;D;0\007'".into(), per_jump: 2, ..Default::default() };
    assert!(g.prepare_plan(&plan, &members));
    for n in [1, 2, 1] {
        assert!(g.advance(&members));
        lab_wait(&mut g, |g| !g.busy());
        assert_eq!(g.runs.last().unwrap().machines.len(), n);
    }
    g.run("printf 'Confirm? '; read x", &members);
    lab_wait(&mut g, |g| g.runs.last().unwrap().machines.iter().all(|m| matches!(m.state, State::Waiting(_))));
    assert_eq!(g.questions().len(), 2);
    assert!(!g.reply("yes", false));
}

/// B legge senza una domanda visibile: la risposta per A non deve finire nella sua PTY.
#[test]
fn group_reply_only_reaches_waiting_shell() {
    use duckterm::group::{Group, Member, State};
    let shells = ["A", "B"].map(|role| {
        let mut p = Profile::of(Kind::Local);
        p.command = format!("/usr/bin/env ROLE={role} PS1=sw# ENV= /bin/sh -i");
        let s = open(p, vec![]);
        until(&s, yes, |s| screen(s).trim_end().ends_with('#'));
        s
    });
    let members: Vec<_> = shells.iter().enumerate().map(|(i, s)| Member { tab: i as u64, name: i.to_string(), s, agent: false, asking: false }).collect();
    let mut g = Group::new("lab".into());
    // Un agente ha già prenotato la prima sessione. Il comando comune deve restare fuori.
    let claim = shells[0].shared.claim().unwrap();
    let before = shells[0].shared.typed();
    g.run("echo skipped", &members[..1]);
    assert!(matches!(g.runs[0].machines[0].state, State::Failed(_)));
    assert_eq!(shells[0].shared.typed(), before);
    drop(claim);
    g.runs.clear();
    let confirmed = g.targets(&members);
    let mut swapped = members;
    swapped[0].tab = 99;
    assert_ne!(g.targets(&swapped), confirmed);
    swapped[0].tab = 0;
    let members = swapped;
    assert_eq!(g.targets(&members), confirmed);
    g.run("if [ $ROLE = A ]; then printf 'Confirm? '; fi; read x; echo got-$x", &members);
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        g.poll();
        if matches!(g.runs[0].machines[0].state, State::Waiting(_)) {
            break;
        }
        assert!(Instant::now() < end, "{}", screen(&shells[0]));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(matches!(g.runs[0].machines[1].state, State::Running));
    let before = shells[1].shared.typed();
    assert!(!g.reply("secret", true));
    assert!(g.reply("alpha", false));
    until(&shells[0], yes, |s| screen(s).contains("got-alpha"));
    assert_eq!(shells[1].shared.typed(), before);
    // La domanda è sparita: nemmeno una seconda risposta può diventare input libero.
    assert!(!g.reply("again", false));
    assert_eq!(shells[1].shared.typed(), before);
    shells[1].shared.input(*b"beta\r");
    until(&shells[1], yes, |s| screen(s).contains("got-beta"));
    assert!(!screen(&shells[1]).contains("alpha"));
}

#[test]
fn group_deadline_is_local_and_observing_does_not_send_input() {
    use duckterm::group::{Group, Member, State};
    let shells = [0, 1].map(|_| {
        let mut p = Profile::of(Kind::Local);
        p.command = "/usr/bin/env PS1=sw# ENV= /bin/sh -i".into();
        let s = open(p, vec![]);
        until(&s, yes, |s| screen(s).trim_end().ends_with('#'));
        s
    });
    let members: Vec<_> = shells.iter().enumerate().map(|(i, s)| Member { tab: i as u64, name: i.to_string(), s, agent: false, asking: false }).collect();
    let mut g = Group::new("lab".into());
    g.run("read x; echo got-$x", &members);
    let before = shells[0].shared.typed();
    let other = g.runs[0].machines[1].deadline;
    g.runs[0].machines[0].deadline = Instant::now();
    g.poll();
    assert!(matches!(g.runs[0].machines[0].state, State::Uncertain));
    assert!(matches!(g.runs[0].machines[1].state, State::Running));
    assert!(shells[0].shared.claim().is_none());
    assert!(g.finished().is_none());
    assert!(!g.observe(1));
    assert!(g.observe(0));
    assert_eq!(g.runs[0].machines[1].deadline, other);
    assert!(g.runs[0].machines[0].deadline > Instant::now());
    assert_eq!(shells[0].shared.typed(), before);
    for s in &shells {
        s.shared.input(*b"late\r");
    }
    let end = Instant::now() + Duration::from_secs(5);
    while g.busy() {
        g.poll();
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(g.runs[0].machines.iter().all(|m| m.text.contains("got-late")));
}

/// Tre shell, un comando: chi trova, chi no, chi sbaglia; e un paginatore da far scorrere.
#[test]
fn group_runs_everywhere_and_sorts_the_answers() {
    use duckterm::capture::Outcome;
    use duckterm::group::{Group, Member, State};

    let base = std::env::temp_dir().join(format!("duckterm-group-{}", std::process::id()));
    let names = ["uno", "due", "tre"];
    let all: Vec<Session> = names
        .iter()
        .map(|n| {
            let d = base.join(n);
            std::fs::create_dir_all(&d).unwrap();
            let mut p = Profile::of(Kind::Local);
            p.name = n.to_string();
            p.command = "/usr/bin/env PS1=sw# ENV= /bin/sh -i".into();
            p.cwd = d.display().to_string();
            open(p, vec![])
        })
        .collect();
    std::fs::write(base.join("due/x.conf"), "").unwrap();
    for s in &all {
        until(s, yes, |s| screen(s).trim_end().ends_with('#'));
    }
    let members: Vec<Member> =
        all.iter().enumerate().map(|(i, s)| Member { tab: i as u64, name: names[i].into(), s, agent: false, asking: false }).collect();
    let mut g = Group::new("prova".into());
    let mut go = |cmd: &str, answer: Option<&str>| -> Vec<(Option<Outcome>, String)> {
        g.run(cmd, &members);
        let end = Instant::now() + Duration::from_secs(20);
        let mut answered = false;
        while g.busy() {
            g.poll();
            let waiting = g.runs.last().unwrap().machines.iter().filter(|m| matches!(m.state, State::Waiting(_))).count();
            if let Some(a) = answer.filter(|_| waiting == 3 && !answered) {
                assert!(g.reply(a, true));
                answered = true;
            }
            assert!(Instant::now() < end, "{cmd}: {}", screen(&all[0]));
            std::thread::sleep(Duration::from_millis(10));
        }
        let r = g.runs.last().unwrap();
        r.machines.iter().map(|m| (if let State::Done(o) = m.state { Some(o) } else { None }, m.text.clone())).collect()
    };
    for cmd in ["echo controllo; true", "echo controllo; false"] {
        assert_eq!(go(cmd, None)[0], (Some(Outcome::Hit), "controllo".into()));
    }
    assert_eq!(go("echo $?", None)[0].1, "1");
    let osc = r"printf 'ok\033[0m\033]133;D;17\007'";
    assert_eq!(go(osc, None)[0], (Some(Outcome::Error), "ok".into()));
    let r = go("find . -name x.conf", None);
    assert_eq!(r[0], (Some(Outcome::Nothing), String::new()));
    assert_eq!(r[1], (Some(Outcome::Hit), "./x.conf".into()));
    assert_eq!(go("comando_che_non_esiste", None)[2].0, Some(Outcome::Error));
    let more = r"stty -icanon -echo; echo prima; printf ' --More-- '; dd bs=1 count=1 2>/dev/null >/dev/null; printf '\r          \r'; echo dopo; stty sane";
    for (o, t) in go(more, None) {
        assert_eq!((o, t.as_str()), (Some(Outcome::Hit), "prima\ndopo"));
    }
    // Come sudo: una domanda, una risposta per tutte, che non compare nel risultato.
    let sudo = "stty -echo; printf 'Password: '; read x; stty echo; echo; echo ok-$x";
    for (o, t) in go(sudo, Some("papera")) {
        assert_eq!((o, t.as_str()), (Some(Outcome::Hit), "Password:\nok-papera"));
    }
    use duckterm::group::{Completion, as_text};
    assert_eq!(g.runs[0].machines[0].completion, Some(Completion::Heuristic));
    let marked = &g.runs[3];
    assert_eq!(marked.machines[0].completion, Some(Completion::Osc133D(Some(17))));
    assert!(as_text(marked).contains("OSC 133 D: 17"));
}

/// Disconnettere è immediato anche con un incolla che nessuno legge, e poi ci si ricollega.
#[test]
fn disconnect_is_prompt_and_leaves_nothing_behind() {
    let Some(srv) = server("disc", "") else { return };
    let mut p = profile(&srv);
    p.steps = vec![Step { expect: String::new(), send: "stty raw -echo; echo pron''to; sleep 600".into() }];
    let s = open(p.clone(), vec![]);
    until(&s, yes, |s| is_open(s) && screen(s).contains("pronto"));
    s.shared.input(vec![b'x'; 30_000_000]);
    std::thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    s.disconnect();
    until(&s, yes, |s| s.shared.status() == Status::Closed(None));
    assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
    let again = open(p, vec![]);
    until(&again, yes, is_open);

    // Una domanda rimasta in sospeso sparisce con la sessione.
    duckterm::store::trust_host("127.0.0.1", srv.port, "SHA256:altra").unwrap();
    let asking = open(profile(&srv), vec![]);
    let end = Instant::now() + Duration::from_secs(10);
    while !asking.shared.has_ask() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    asking.disconnect();
    until(&asking, yes, |s| s.shared.status() == Status::Closed(None));
    assert!(!asking.shared.has_ask());

    let mut p = Profile::of(Kind::Local);
    p.command = "/bin/sh -c 'echo pid:$$:; exec sleep 600'".into();
    let l = open(p, vec![]);
    until(&l, yes, |s| screen(s).matches(':').count() > 1);
    let pid = screen(&l).split(':').nth(1).unwrap().to_string();
    l.disconnect();
    assert_eq!(l.shared.status(), Status::Closed(None));
    let end = Instant::now() + Duration::from_secs(5);
    while Path::new("/proc").join(&pid).exists() {
        assert!(Instant::now() < end, "il processo {pid} è ancora vivo");
        std::thread::sleep(Duration::from_millis(20));
    }
}

const SFTP: &str = "Subsystem sftp internal-sftp\nAllowAgentForwarding yes";

/// Aspetta la fine di una copia; torna come è andata e le domande fatte.
fn finish(s: &Session, m: &duckterm::files::Move, answer: impl Fn(&str) -> Option<Vec<String>>) -> (duckterm::files::End, Vec<String>) {
    let seen = until(s, answer, |_| m.end().is_some());
    (m.end().unwrap().0, seen)
}

fn sftp_session(srv: &Server, dir: &Path) -> Session {
    std::fs::create_dir_all(dir).unwrap();
    let mut p = profile(srv);
    p.steps = vec![Step { expect: String::new(), send: format!("cd {} && echo pron''to", dir.display()) }];
    let s = open(p, vec![]);
    until(&s, yes, |s| is_open(s) && screen(s).contains("pronto") && s.shared.remote().is_some());
    s
}

#[test]
fn files_go_where_the_shell_is_and_come_back_whole() {
    use duckterm::files::{Dest, End, Spot, copy};
    let Some(srv) = server("sftp", SFTP) else { return };
    let (far, near, back) = (srv.dir.join("lontano"), srv.dir.join("qui"), srv.dir.join("tornati"));
    let s = sftp_session(&srv, &far);
    let r = s.shared.remote().unwrap();
    std::fs::create_dir_all(near.join("cosa/dentro")).unwrap();
    std::fs::create_dir_all(&back).unwrap();
    // Non multiplo di nessun blocco, e senza ripetizioni che nascondano pezzi scambiati.
    let big: Vec<u8> = (0..40_000_003u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    std::fs::write(near.join("cosa/grande"), &big).unwrap();
    std::fs::write(near.join("cosa/dentro/è vuoto"), "").unwrap();
    std::os::unix::fs::symlink(&near, near.join("cosa/giro")).unwrap();

    let t = Instant::now();
    let m = copy(&s.shared, 1, vec![Spot::Here(near.join("cosa"))], Dest::There(r.clone(), None), Default::default());
    assert_eq!(finish(&s, &m, yes), (End::Done, vec![]));
    eprintln!("su: {:.0} MB/s", 40.0 / t.elapsed().as_secs_f64());
    assert!(std::fs::read(far.join("cosa/grande")).unwrap() == big);
    assert!(far.join("cosa/dentro/è vuoto").exists());
    assert!(!far.join("cosa/giro").exists(), "un collegamento a una cartella non si segue");
    assert_eq!(m.place(), far.display().to_string());
    assert_eq!(m.bytes(), (big.len() as u64, big.len() as u64));

    let t = Instant::now();
    let m = copy(&s.shared, 2, vec![Spot::There(r.clone(), far.join("cosa").display().to_string())], Dest::Here(back.clone()), Default::default());
    assert_eq!(finish(&s, &m, yes), (End::Done, vec![]));
    eprintln!("giù: {:.0} MB/s", 40.0 / t.elapsed().as_secs_f64());
    assert!(std::fs::read(back.join("cosa/grande")).unwrap() == big);

    // Un file che dichiara di essere vuoto e non lo è: di quelli ce n'è in /proc, solo su Linux.
    if cfg!(target_os = "linux") {
        let m = copy(&s.shared, 3, vec![Spot::There(r.clone(), "/proc/version".into())], Dest::Here(back.clone()), Default::default());
        assert_eq!(finish(&s, &m, yes).0, End::Done);
        assert_eq!(std::fs::read(back.join("version")).unwrap(), std::fs::read("/proc/version").unwrap());
    }

    // Chi c'è già si sostituisce solo se si dice di sì, tenendo i suoi permessi.
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(near.join("conf"), "nuovo").unwrap();
    std::fs::write(far.join("conf"), "vecchio").unwrap();
    std::fs::set_permissions(far.join("conf"), std::fs::Permissions::from_mode(0o640)).unwrap();
    let put = || copy(&s.shared, 4, vec![Spot::Here(near.join("conf"))], Dest::There(r.clone(), None), Default::default());
    assert_eq!(finish(&s, &put(), |_| None), (End::Stopped, vec!["Sostituire?".into()]));
    assert_eq!(std::fs::read_to_string(far.join("conf")).unwrap(), "vecchio");
    assert_eq!(finish(&s, &put(), yes).0, End::Done);
    assert_eq!(std::fs::read_to_string(far.join("conf")).unwrap(), "nuovo");
    assert_eq!(std::fs::metadata(far.join("conf")).unwrap().permissions().mode() & 0o777, 0o640);

    // Copiato su sé stesso resta intero.
    let me = Spot::There(r.clone(), far.join("cosa/grande").display().to_string());
    let m = copy(&s.shared, 5, vec![me], Dest::There(r.clone(), Some(far.join("cosa").display().to_string())), Default::default());
    assert_eq!(finish(&s, &m, yes).0, End::Done);
    assert!(std::fs::read(far.join("cosa/grande")).unwrap() == big);

    // Fermata a metà non lascia pezzi in giro.
    std::fs::File::create(near.join("enorme")).unwrap().set_len(4_000_000_000).unwrap();
    let m = copy(&s.shared, 6, vec![Spot::Here(near.join("enorme"))], Dest::There(r.clone(), None), Default::default());
    until(&s, yes, |_| m.bytes().0 > 0);
    m.stop();
    assert_eq!(finish(&s, &m, yes).0, End::Stopped);
    let left: Vec<_> = std::fs::read_dir(&far).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.len(), 2, "{left:?}");

    let m = copy(&s.shared, 7, vec![Spot::There(r, "/non/c'è".into())], Dest::Here(back), Default::default());
    assert_eq!(finish(&s, &m, yes).0, End::Failed("/non/c'è: non esiste".into()));
}

#[test]
fn files_from_one_machine_to_another_and_a_folder_to_browse() {
    use duckterm::files::{Browser, Dest, End, Spot, copy};
    let (Some(a), Some(b)) = (server("da", SFTP), server("a", SFTP)) else { return };
    let (da, db) = (a.dir.join("casa"), b.dir.join("casa"));
    let (sa, sb) = (sftp_session(&a, &da), sftp_session(&b, &db));
    let data = vec![7u8; 3_000_001];
    std::fs::write(da.join("x"), &data).unwrap();
    let m = copy(&sb.shared, 1, vec![Spot::There(sa.shared.remote().unwrap(), da.join("x").display().to_string())], Dest::There(sb.shared.remote().unwrap(), None), Default::default());
    assert_eq!(finish(&sb, &m, yes).0, End::Done);
    assert!(std::fs::read(db.join("x")).unwrap() == data);

    // Un gruppo con la cartella condivisa: lo stesso file, nello stesso posto, nello stesso momento.
    let from = || vec![Spot::There(sa.shared.remote().unwrap(), da.join("x").display().to_string())];
    let same = |n| copy(&sb.shared, n, from(), Dest::There(sb.shared.remote().unwrap(), Some(db.join("insieme").display().to_string())), Default::default());
    std::fs::create_dir(db.join("insieme")).unwrap();
    let (m, n) = (same(2), same(3));
    assert_eq!((finish(&sb, &m, yes).0, finish(&sb, &n, yes).0), (End::Done, End::Done));
    assert!(std::fs::read(db.join("insieme/x")).unwrap() == data);
    assert_eq!(std::fs::read_dir(db.join("insieme")).unwrap().count(), 1, "niente di provvisorio");
    std::fs::remove_dir_all(db.join("insieme")).unwrap();

    let v = Browser::new(duckterm::files::Machine::There(sb.shared.remote().unwrap()), sb.shared.clone());
    let ready = |v: &Browser| until(&sb, yes, |_| v.shelf(|s| !s.busy));
    let names = |v: &Browser| v.shelf(|s| s.list.iter().map(|e| e.name.clone()).collect::<Vec<_>>());
    v.go(None);
    ready(&v);
    assert_eq!(v.shelf(|s| s.path.clone()), db.display().to_string());
    v.make(db.join("Zeta").display().to_string(), true);
    ready(&v);
    assert_eq!(names(&v), ["Zeta", "x"], "prima le cartelle");
    v.rename(vec![(db.join("x").display().to_string(), db.join("Zeta/y").display().to_string())]);
    ready(&v);
    assert!(db.join("Zeta/y").exists());
    // Annullare lo rimette dov'era, e una volta sola.
    v.undo();
    ready(&v);
    assert!(db.join("x").exists() && !v.can_undo());
    let at = |n: &str| db.join(n).display().to_string();
    v.rename(vec![(at("x"), at("Zeta/y"))]);
    ready(&v);
    // Due nomi che si scambiano il posto.
    std::fs::write(db.join("Zeta/z"), "z").unwrap();
    v.rename(vec![(at("Zeta/y"), at("Zeta/z")), (at("Zeta/z"), at("Zeta/y"))]);
    ready(&v);
    assert_eq!((v.shelf(|s| s.error.clone()), std::fs::read(db.join("Zeta/y")).unwrap()), (None, b"z".to_vec()));
    // Uno dei due non c'è: si torna com'era.
    v.rename(vec![(at("Zeta/y"), at("Zeta/z")), (at("Zeta/z"), at("Zeta/no/w"))]);
    ready(&v);
    assert!(v.shelf(|s| s.error.is_some()) && std::fs::read(db.join("Zeta/y")).unwrap() == b"z");
    // Tutto ciò che c'è sotto, con il percorso nel nome.
    let t = v.tree(at("").trim_end_matches('/').into(), false);
    until(&sb, yes, |_| !t.read().2);
    let mut under: Vec<String> = t.read().0.iter().map(|e| e.name.clone()).collect();
    under.sort();
    assert_eq!(under, ["Zeta", "Zeta/y", "Zeta/z"]);
    let (tx, rx) = std::sync::mpsc::channel();
    v.peek(at("Zeta/z"), false, 1000, move |r| tx.send(matches!(r, Ok(duckterm::files::Inside::File(b)) if b.len() == 1000)).unwrap());
    assert!(rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
    // Una copia accanto all'originale prende un numero.
    let m = copy(&sb.shared, 9, vec![Spot::There(sb.shared.remote().unwrap(), at("Zeta/y"))], Dest::There(sb.shared.remote().unwrap(), Some(at("Zeta"))), Default::default());
    assert_eq!(finish(&sb, &m, yes).0, End::Done);
    assert!(db.join("Zeta/y (2)").exists());
    // Il collegamento si toglie, ciò a cui porta resta.
    std::os::unix::fs::symlink(&da, db.join("Zeta/via")).unwrap();
    v.remove(db.display().to_string(), v.shelf(|s| s.list.to_vec()));
    ready(&v);
    assert_eq!((names(&v).len(), v.shelf(|s| s.error.clone())), (0, None));
    assert!(da.join("x").exists());
    v.go(Some("/non/esiste".into()));
    ready(&v);
    assert!(v.shelf(|s| s.error.is_some() && s.path == db.display().to_string()), "un errore lascia dov'eri");
    // Un file nuovo non ne copre uno che c'è; eliminato, se ne va solo quando non si può più ripensarci.
    v.go(Some(db.display().to_string()));
    ready(&v);
    std::fs::write(db.join("nota"), "x").unwrap();
    v.make(at("nota"), false);
    ready(&v);
    assert!(v.shelf(|s| s.error.is_some()) && std::fs::read_to_string(db.join("nota")).unwrap() == "x");
    let all = v.shelf(|s| s.list.to_vec());
    v.discard(db.display().to_string(), all.clone());
    assert_eq!((v.going().map(|g| g.0), v.leaving()), (Some(1), vec![at("nota")]));
    v.restore();
    assert!(v.going().is_none() && v.leaving().is_empty());
    v.discard(db.display().to_string(), all);
    assert!(db.join("nota").exists());
    until(&sb, yes, |_| v.leaving().is_empty());
    assert!(!db.join("nota").exists());
}

/// Spostare toglie l'originale solo dopo, e mai se la copia è lui stesso.
#[test]
fn moving_from_one_machine_to_another() {
    use duckterm::files::{Dest, End, Spot, shift};
    let (Some(a), Some(b)) = (server("sposta-da", SFTP), server("sposta-a", SFTP)) else { return };
    let (da, db) = (a.dir.join("casa"), b.dir.join("casa"));
    let (sa, sb) = (sftp_session(&a, &da), sftp_session(&b, &db));
    let from = |p: &std::path::Path| vec![Spot::There(sa.shared.remote().unwrap(), p.display().to_string())];
    let to = |p: &std::path::Path| Dest::There(sb.shared.remote().unwrap(), Some(p.display().to_string()));
    std::fs::create_dir_all(da.join("dir/sotto")).unwrap();
    std::fs::write(da.join("dir/sotto/x"), "ciao").unwrap();
    std::os::unix::fs::symlink("sotto/x", da.join("dir/via")).unwrap();
    let m = shift(&sb.shared, 1, from(&da.join("dir")), to(&db));
    assert_eq!(finish(&sb, &m, yes).0, End::Done);
    assert_eq!(std::fs::read(db.join("dir/sotto/x")).unwrap(), b"ciao");
    assert!(!da.join("dir").exists());

    // Lo stesso posto, visto da due sessioni.
    std::fs::write(da.join("y"), "resta").unwrap();
    let m = shift(&sb.shared, 2, from(&da.join("y")), to(&da));
    assert!(matches!(finish(&sb, &m, yes).0, End::Failed(_)));
    assert_eq!(std::fs::read(da.join("y")).unwrap(), b"resta");
    assert_eq!(std::fs::read_dir(&da).unwrap().count(), 1, "niente di provvisorio");

    // Un collegamento a una cartella non si copia: la sua cartella resta, e lo si dice.
    std::fs::create_dir(da.join("misto")).unwrap();
    std::os::unix::fs::symlink("/etc", da.join("misto/etc")).unwrap();
    let m = shift(&sb.shared, 3, from(&da.join("misto")), to(&db));
    assert!(matches!(finish(&sb, &m, yes).0, End::Failed(_)));
    assert!(da.join("misto/etc").is_symlink());

    // Da questo computer.
    let near = a.dir.join("z");
    std::fs::write(&near, "via").unwrap();
    let m = shift(&sb.shared, 4, vec![Spot::Here(near.clone())], to(&db));
    assert_eq!(finish(&sb, &m, yes).0, End::Done);
    assert!(!near.exists() && db.join("z").exists());
}

/// Senza chiederlo il server non arriva all'agente; chiedendolo sì.
#[test]
fn agent_only_when_allowed() {
    let Some(srv) = server("agente", SFTP) else { return };
    let sock = srv.dir.join("agente.sock");
    let mut agent = Command::new("ssh-agent").args(["-D", "-a"]).arg(&sock).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while !sock.exists() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    let ok = Command::new("ssh-add").arg("-q").arg(srv.dir.join("user")).env("SSH_AUTH_SOCK", &sock).status().unwrap();
    assert!(ok.success());
    // SAFETY: gli altri test usano solo chiavi loro, e nessuno legge questa variabile mentre cambia.
    unsafe { std::env::set_var("SSH_AUTH_SOCK", &sock) };
    let mut p = profile(&srv);
    p.steps = vec![Step { expect: String::new(), send: "ssh-add -l; echo fi''ne".into() }];
    let s = open(p.clone(), vec![]);
    until(&s, yes, |s| screen(s).contains("fine"));
    assert!(!screen(&s).contains("ED25519"), "{}", screen(&s));
    p.agent = true;
    let s = open(p, vec![]);
    until(&s, yes, |s| screen(s).contains("fine"));
    assert!(screen(&s).contains("ED25519"), "{}", screen(&s));
    let _ = agent.kill();
    let _ = agent.wait();
}

/// Caduta e ripresa: lo schermo di prima resta, e si può di nuovo scrivere.
#[test]
fn reopening_keeps_the_screen() {
    let Some(srv) = server("ancora", "") else { return };
    let mut s = open(profile(&srv), vec![]);
    until(&s, yes, is_open);
    s.shared.input(*b"echo pri''ma; printf '\\033[?1049h\\033[?1000h'\r");
    until(&s, yes, |s| s.screen.lock().mode().contains(alacritty_terminal::term::TermMode::ALT_SCREEN));
    s.disconnect();
    until(&s, yes, |s| failed(s).is_some());
    let p = s.profile.clone();
    assert!(s.reopen(p, vec![]));
    until(&s, yes, is_open);
    s.shared.input(*b"echo do''po\r");
    until(&s, yes, |s| screen(s).contains("dopo"));
    assert!(screen(&s).contains("prima"));
    assert!(!s.shared.refused());
}

/// Ciò che va storto non porta via niente: né i file di prima, né il resto della copia.
#[test]
fn nothing_is_lost_when_something_goes_wrong() {
    use duckterm::files::{Browser, Dest, End, Spot, copy};
    use std::os::unix::fs::PermissionsExt;
    let Some(srv) = server("guai", SFTP) else { return };
    let Some(hard) = server("rigido", "Subsystem sftp internal-sftp -P posix-rename,rename") else { return };
    let (far, near, old) = (srv.dir.join("lontano"), srv.dir.join("qui"), hard.dir.join("casa"));
    let (s, h) = (sftp_session(&srv, &far), sftp_session(&hard, &old));
    let (r, rh) = (s.shared.remote().unwrap(), h.shared.remote().unwrap());
    let there = |r: &std::sync::Arc<duckterm::files::Remote>, p: PathBuf| Spot::There(r.clone(), p.display().to_string());
    let names = |d: &Path| {
        let mut v: Vec<String> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    };
    for d in ["a", "b", "prog"] {
        std::fs::create_dir_all(near.join(d)).unwrap();
    }

    // Un server che non lascia rinominare: il vecchio resta, il pezzo nuovo no.
    std::fs::write(old.join("conf"), "vecchio").unwrap();
    std::fs::write(near.join("conf"), "nuovo").unwrap();
    let m = copy(&h.shared, 1, vec![Spot::Here(near.join("conf"))], Dest::There(rh, None), Default::default());
    assert!(matches!(finish(&h, &m, yes).0, End::Failed(_)));
    assert_eq!((names(&old), std::fs::read_to_string(old.join("conf")).unwrap()), (vec!["conf".into()], "vecchio".into()));

    // Lo stesso nome da due cartelle.
    std::fs::write(near.join("a/x.txt"), "a").unwrap();
    std::fs::write(near.join("b/x.txt"), "b").unwrap();
    let m = copy(&s.shared, 2, vec![Spot::Here(near.join("a/x.txt")), Spot::Here(near.join("b/x.txt"))], Dest::There(r.clone(), None), Default::default());
    assert_eq!(finish(&s, &m, yes).0, End::Done);
    assert_eq!((names(&far), std::fs::read_to_string(far.join("x (2).txt")).unwrap()), (vec!["x (2).txt".into(), "x.txt".into()], "b".into()));

    // Un collegamento rotto, una FIFO, una chiave privata: arriva tutto il resto, e resta privato.
    std::fs::write(near.join("prog/id"), "chiave").unwrap();
    std::fs::set_permissions(near.join("prog/id"), std::fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink("/non/c'è", near.join("prog/rotto")).unwrap();
    assert!(Command::new("mkfifo").arg(near.join("prog/tubo")).status().unwrap().success());
    for (n, from, to) in [
        (3, Spot::Here(near.join("prog")), Dest::There(r.clone(), None)),
        (4, there(&r, near.join("prog")), Dest::Here(srv.dir.join("tornati"))),
    ] {
        std::fs::create_dir_all(srv.dir.join("tornati")).unwrap();
        let m = copy(&s.shared, n, vec![from], to, Default::default());
        assert!(matches!(finish(&s, &m, yes).0, End::Failed(e) if e.starts_with("Non copiati: 1")), "{:?}", m.end());
    }
    for d in [far.join("prog"), srv.dir.join("tornati/prog")] {
        assert_eq!(names(&d), ["id"]);
        assert_eq!(std::fs::metadata(d.join("id")).unwrap().permissions().mode() & 0o777, 0o600);
    }

    // Una cartella non ancora letta non è la radice.
    let m = copy(&s.shared, 5, vec![Spot::Here(near.join("conf"))], Dest::There(r.clone(), Some(String::new())), Default::default());
    assert!(matches!(finish(&s, &m, yes).0, End::Failed(_)));

    // Si toglie dalla cartella in cui si è scelto, anche se nel frattempo se ne è aperta un'altra;
    // e spostando non si copre un omonimo.
    let v = Browser::new(duckterm::files::Machine::There(r.clone()), s.shared.clone());
    let ready = || until(&s, yes, |_| v.shelf(|s| !s.busy));
    let at = |p: &str| near.join(p).display().to_string();
    v.go(Some(at("a")));
    ready();
    let picked = v.shelf(|s| s.list.to_vec());
    v.go(Some(at("b")));
    ready();
    v.rename(vec![(at("a/x.txt"), at("b/x.txt"))]);
    ready();
    assert!(v.shelf(|s| s.error.is_some()) && std::fs::read_to_string(near.join("b/x.txt")).unwrap() == "b");
    v.remove(at("a"), picked);
    ready();
    assert_eq!((names(&near.join("a")).len(), names(&near.join("b")).len()), (0, 1));
}

/// Morto il canale dei file se ne apre un altro, e caduta la connessione i pezzi si tolgono tornando.
/// Il processo da chiudere si riconosce da `/proc`: solo Linux.
#[test]
#[cfg(target_os = "linux")]
fn sftp_comes_back_and_cleans_up() {
    use duckterm::files::{Browser, Dest, End, Spot, copy};
    let Some(srv) = server("torna", "Subsystem sftp /usr/lib/openssh/sftp-server") else { return };
    let far = srv.dir.join("lontano");
    let mut s = sftp_session(&srv, &far);
    let r = s.shared.remote().unwrap();
    let v = Browser::new(duckterm::files::Machine::There(r.clone()), s.shared.clone());
    let look = || {
        v.go(Some(far.display().to_string()));
        until(&s, yes, |_| v.shelf(|s| !s.busy));
        v.shelf(|s| s.error.clone())
    };
    assert_eq!(look(), None);
    let kill = format!("for p in $(pgrep -x sftp-server); do grep -qz 'SSH_CONNECTION=.* {}$' /proc/$p/environ && kill $p; done", srv.port);
    assert!(Command::new("sh").args(["-c", &kill]).status().is_ok());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(look(), None);

    let big = srv.dir.join("grande");
    std::fs::File::create(&big).unwrap().set_len(6_000_000_000).unwrap();
    let m = copy(&s.shared, 1, vec![Spot::Here(big)], Dest::There(r, None), Default::default());
    until(&s, yes, |_| m.bytes().0 > 100_000_000);
    s.disconnect();
    assert!(matches!(finish(&s, &m, yes).0, End::Failed(_)));
    let left = || std::fs::read_dir(&far).unwrap().count();
    assert_eq!(left(), 1, "il pezzo rimasto");
    until(&s, yes, |s| failed(s).is_some());
    let p = s.profile.clone();
    assert!(s.reopen(p, vec![]));
    until(&s, yes, |_| left() == 0);
}
