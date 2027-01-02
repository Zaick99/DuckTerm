//! Le connessioni salvate e le preferenze. Solo dati: nessuna logica di rete o di interfaccia.

use crate::lang::tr;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Ssh,
    Telnet,
    Serial,
    Raw,
    Local,
}

impl Kind {
    #[cfg(not(handheld))]
    pub const ALL: &[Kind] = &[Kind::Ssh, Kind::Telnet, Kind::Serial, Kind::Raw, Kind::Local];
    /// iOS non lascia avviare altri programmi, quindi neppure una shell.
    #[cfg(target_os = "ios")]
    pub const ALL: &[Kind] = &[Kind::Ssh, Kind::Telnet, Kind::Raw];
    /// Android non espone le porte seriali alle app senza root.
    #[cfg(target_os = "android")]
    pub const ALL: &[Kind] = &[Kind::Ssh, Kind::Telnet, Kind::Raw, Kind::Local];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Ssh => "SSH",
            Kind::Telnet => "Telnet",
            Kind::Serial => tr("Seriale"),
            Kind::Raw => "TCP",
            Kind::Local => tr("Locale"),
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            Kind::Ssh => 22,
            Kind::Telnet => 23,
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Auth {
    /// Agente, chiavi, password: nell'ordine, finché una funziona.
    #[default]
    Auto,
    Password,
    Key,
    Agent,
}

impl Auth {
    pub const ALL: &[Auth] = &[Auth::Auto, Auth::Password, Auth::Key, Auth::Agent];
    pub fn label(self) -> &'static str {
        match self {
            Auth::Auto => "Auto",
            Auth::Password => tr("Password"),
            Auth::Key => "Private key",
            Auth::Agent => "SSH agent",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum ForwardKind {
    #[default]
    Local,
    Remote,
    Dynamic,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Forward {
    pub kind: ForwardKind,
    pub bind: String,
    pub port: u16,
    pub target: String,
    pub target_port: u16,
}

impl Default for Forward {
    fn default() -> Self {
        Self { kind: ForwardKind::Local, bind: "127.0.0.1".into(), port: 8080, target: "127.0.0.1".into(), target_port: 80 }
    }
}

/// Un passo degli script di accesso: aspetta un testo, poi invia una riga.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub expect: String,
    pub send: String,
}

/// Da dove si passa per arrivare al server.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Way {
    #[default]
    Direct,
    Jump,
    /// Un programma che parla col server dai suoi flussi, come `ProxyCommand`.
    Command,
    Socks,
    Http,
}

impl Way {
    pub const ALL: &[Way] = &[Way::Direct, Way::Jump, Way::Command, Way::Socks, Way::Http];
    pub fn label(self) -> &'static str {
        match self {
            Way::Direct => "Direct",
            Way::Jump => "Jump host",
            Way::Command => "ProxyCommand",
            Way::Socks => "SOCKS5",
            Way::Http => "HTTP",
        }
    }
}

#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Proxy {
    /// `%h` e `%p` diventano l'host e la porta.
    pub command: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
}

/// Gli algoritmi ammessi, col nome che hanno nel protocollo. Una voce vuota: li sceglie DuckTerm.
#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Algs {
    pub cipher: Vec<String>,
    pub kex: Vec<String>,
    pub mac: Vec<String>,
    pub key: Vec<String>,
    pub zip: Vec<String>,
}

/// Cosa può fare un agente nel gruppo in cui sta la sua scheda.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Reach {
    /// Lo si chiede una volta, quando entra nel gruppo.
    #[default]
    Ask,
    /// Guarda gli schermi, senza scriverci.
    Read,
    Full,
    Never,
}

impl Reach {
    pub const ALL: &[Reach] = &[Reach::Ask, Reach::Read, Reach::Full, Reach::Never];
    pub fn label(self) -> &'static str {
        match self {
            Reach::Ask => tr("Chiedi una volta"),
            Reach::Read => tr("Solo lettura"),
            Reach::Full => tr("Possono eseguire"),
            Reach::Never => tr("Mai"),
        }
    }
}

/// Le impostazioni di un gruppo: valgono per le sue connessioni, dove queste non ne hanno una loro.
#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Team {
    /// A cosa serve, detto da chi l'ha creato.
    pub about: String,
    pub base: Profile,
    pub agents: Reach,
}

/// Separato da `script`: passare da SSH a Locale non deve eseguire comandi del server.
#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Startup {
    pub enabled: bool,
    pub lines: String,
    pub prompt: String,
    pub delay_ms: u16,
    pub restore: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub startup: Startup,
    pub name: String,
    /// Le connessioni con lo stesso gruppo si aprono e si comandano insieme.
    pub group: String,
    pub tags: Vec<String>,
    pub environment: String,
    /// Il nome di un'icona da mostrare davanti alla scheda.
    pub icon: String,
    pub kind: Kind,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth: Auth,
    pub password: String,
    /// Percorso di un file oppure il testo PEM incollato.
    pub key: String,
    pub key_pass: String,
    /// Nome di una connessione SSH salvata, oppure `utente@host:porta`.
    pub jump: String,
    pub keepalive: u32,
    pub forwards: Vec<Forward>,
    /// Rifiuta i server che non offrono uno scambio di chiavi post-quantum.
    pub pq_only: bool,
    /// Il server può usare le chiavi dell'agente SSH di questo computer.
    pub agent: bool,
    /// Aggiunge gli algoritmi SHA-1/CBC per gli apparati vecchi.
    pub legacy: bool,
    pub backspace_h: bool,
    pub device: String,
    pub baud: u32,
    pub data_bits: u8,
    pub stop_bits: u8,
    pub parity: char,
    pub flow: char,
    pub command: String,
    pub cwd: String,
    pub steps: Vec<Step>,
    /// Righe da scrivere appena la shell è pronta, dopo i passi.
    pub script: String,
    /// Solo in chiusura esplicita, dopo il ritorno del prompt.
    pub exit_script: String,
    pub way: Way,
    pub proxy: Proxy,
    pub algs: Algs,
    pub x11: bool,
    /// Senza il testo di benvenuto del server.
    pub quiet: bool,
    /// Schermo pulito appena dentro.
    pub clear: bool,
    /// Più schede sulla stessa macchina passano da un solo collegamento.
    pub reuse: bool,
    /// Ricollegandosi torna nella cartella di prima.
    pub stay: bool,
    /// Dopo quanti segnali di vita senza risposta la connessione è caduta.
    pub keepalive_max: u32,
    /// Quanti secondi aspettare che il server sia pronto.
    pub patience: u32,
    /// Il nome del terminale detto al server; vuoto: `xterm-256color`.
    pub term: String,
    /// Variabili d'ambiente, una per riga: `NOME=valore`.
    pub env: String,
    /// Non prende niente dal gruppo.
    pub alone: bool,
    /// Spenta: resta salvata, ma il suo gruppo si apre senza di lei.
    pub off: bool,
    /// La shell locale si apre col prompt e con `ls` di DuckTerm. Si decide aprendola.
    #[serde(skip)]
    pub dressed: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            group: String::new(),
            tags: vec![],
            environment: String::new(),
            icon: String::new(),
            kind: Kind::Ssh,
            host: String::new(),
            port: 22,
            user: String::new(),
            auth: Auth::Auto,
            password: String::new(),
            key: String::new(),
            key_pass: String::new(),
            jump: String::new(),
            keepalive: 30,
            forwards: vec![],
            pq_only: false,
            agent: false,
            legacy: false,
            backspace_h: false,
            device: String::new(),
            baud: 9600,
            data_bits: 8,
            stop_bits: 1,
            parity: 'N',
            flow: 'N',
            command: String::new(),
            cwd: String::new(),
            steps: vec![],
            script: String::new(),
            exit_script: String::new(),
            startup: Startup::default(),
            way: Way::Direct,
            proxy: Proxy::default(),
            algs: Algs::default(),
            x11: false,
            quiet: false,
            clear: false,
            reuse: false,
            stay: false,
            keepalive_max: 3,
            patience: 15,
            term: String::new(),
            env: String::new(),
            alone: false,
            off: false,
            dressed: false,
        }
    }
}

// Niente Debug derivato: stamperebbe le password.
impl std::fmt::Debug for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Profile({:?} {})", self.kind, self.title())
    }
}

impl Profile {
    pub(crate) fn matches_inventory(&self, query: &str) -> bool {
        // Tutto ciò che si legge sulla sua tessera, anche chi entra, la porta e il protocollo.
        let fields = format!("{} {} {} {} {} {}", self.name, self.endpoint(), self.kind.label(), self.group, self.environment, self.tags.join(" ")).to_lowercase();
        query.split_whitespace().all(|word| {
            let key = word.to_lowercase();
            if let Some(tag) = key.strip_prefix('#') {
                !tag.is_empty() && self.tags.iter().any(|t| t.to_lowercase() == tag)
            } else if let Some(env) = key.strip_prefix("env:") {
                !env.is_empty() && self.environment.to_lowercase() == env
            } else {
                fields.contains(&key)
            }
        })
    }

    pub(crate) fn inventory_label(&self) -> String {
        if self.environment.is_empty() { self.name.clone() } else { format!("[{}] {}", self.environment, self.name) }
    }

    pub fn of(kind: Kind) -> Self {
        Self { kind, port: kind.default_port(), ..Default::default() }
    }

    pub fn title(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        match self.kind {
            Kind::Local if self.command.is_empty() => tr("Locale").into(),
            Kind::Local => crate::session::local::split(&self.command)
                .first()
                .and_then(|p| std::path::Path::new(p).file_stem())
                .map_or_else(|| tr("Locale").into(), |n| n.to_string_lossy().into_owned()),
            Kind::Serial => self.device.clone(),
            _ if self.user.is_empty() => self.host.clone(),
            // La porta distingue due macchine dietro allo stesso indirizzo.
            Kind::Ssh if self.port != 22 && self.port != 0 => format!("{}@{}:{}", self.user, self.host, self.port),
            _ => format!("{}@{}", self.user, self.host),
        }
    }

    /// La strada scelta. Le connessioni salvate prima di `way` hanno solo il salto.
    pub fn way(&self) -> Way {
        if self.way == Way::Direct && !self.jump.trim().is_empty() { Way::Jump } else { self.way }
    }

    /// Prende dal gruppo ciò che qui è rimasto com'era in partenza. Credenziali, strada e
    /// scelta degli algoritmi si prendono intere: mescolarle darebbe un accesso che nessuno ha scritto.
    pub fn under(mut self, g: &Profile) -> Profile {
        if self.alone || self.kind == Kind::Local {
            return self;
        }
        let d = Profile::default();
        macro_rules! take {
            ($($f:ident),*) => { $(if self.$f == d.$f { self.$f.clone_from(&g.$f); })* };
        }
        take!(keepalive, keepalive_max, patience, term);
        if self.kind == g.kind {
            take!(user, script, exit_script, steps, env);
        }
        if self.kind == Kind::Ssh {
            take!(algs, x11, agent, quiet, clear, reuse, stay);
            if (self.auth, self.password.is_empty(), self.key.is_empty()) == (d.auth, true, true) {
                take!(auth, password, key, key_pass);
            }
            if self.way() == Way::Direct {
                take!(way, jump, proxy);
            }
            if !(self.pq_only || self.legacy) {
                take!(pq_only, legacy);
            }
            for f in &g.forwards {
                // Due porte uguali non si aprono: vale quella della connessione.
                if !self.forwards.iter().any(|x| (x.kind == ForwardKind::Remote, x.port) == (f.kind == ForwardKind::Remote, f.port)) {
                    self.forwards.push(f.clone());
                }
            }
        } else if self.kind == g.kind && self.password.is_empty() {
            take!(password);
        }
        self
    }

    pub(crate) fn valid_exit_script(&self) -> bool {
        self.exit_script.lines().all(|l| !l.chars().any(char::is_control))
    }

    /// Cosa manca per aprire la connessione, se manca qualcosa.
    pub fn problem(&self) -> Option<&'static str> {
        match self.kind {
            _ if !self.valid_exit_script() => Some(tr("Inserisci comandi senza caratteri di controllo oppure disattiva lo script.")),
            Kind::Local if !self.exit_script.trim().is_empty() && !crate::session::local::interactive(&self.command) => {
                Some(tr("Lo script richiede una shell interattiva, senza comandi aggiuntivi."))
            }
            Kind::Local if self.startup.enabled => {
                let a = &self.startup;
                if !crate::session::local::interactive(&self.command) {
                    Some(tr("Lo script richiede una shell interattiva, senza comandi aggiuntivi."))
                } else if a.lines.trim().is_empty() || a.lines.lines().any(|l| l.chars().any(char::is_control)) || a.prompt.chars().any(char::is_control) {
                    Some(tr("Inserisci comandi senza caratteri di controllo oppure disattiva lo script."))
                } else {
                    None
                }
            }
            Kind::Local => None,
            Kind::Serial if self.device.trim().is_empty() => Some(tr("Scegli la porta seriale")),
            Kind::Serial => None,
            _ if self.host.trim().is_empty() => Some(tr("Scrivi il nome o l'indirizzo dell'host")),
            _ if self.host.trim().contains(char::is_whitespace) => Some(tr("Il nome dell'host non può contenere spazi")),
            _ if self.port == 0 => Some(tr("La porta non può essere 0")),
            Kind::Ssh => match self.way() {
                Way::Jump if self.jump.trim().is_empty() => Some(tr("Scegli il jump host")),
                Way::Command if self.proxy.command.trim().is_empty() => Some(tr("Scrivi il ProxyCommand")),
                Way::Socks | Way::Http if self.proxy.host.trim().is_empty() || self.proxy.port == 0 => Some(tr("Scrivi l'indirizzo e la porta del proxy")),
                _ => None,
            },
            _ => None,
        }
    }

    /// La macchina e chi ci entra: sotto questo nome si ricorda l'ultima cartella.
    pub fn door_name(&self) -> String {
        format!("{}@{}:{}", self.user, self.host.trim().to_lowercase(), self.port)
    }

    /// Indirizzo da mostrare, senza credenziali né opzioni di connessione.
    pub(crate) fn endpoint(&self) -> String {
        if matches!(self.kind, Kind::Serial | Kind::Local) {
            return self.place().to_owned();
        }
        let mut address = String::new();
        if !self.user.is_empty() {
            address.push_str(&self.user);
            address.push('@');
        }
        if self.host.contains(':') && !self.host.starts_with('[') {
            address.push_str(&format!("[{}]", self.host));
        } else {
            address.push_str(&self.host);
        }
        if self.port != 0 {
            address.push_str(&format!(":{}", self.port));
        }
        address
    }

    /// Dove porta, in una riga.
    pub fn place(&self) -> &str {
        match self.kind {
            Kind::Local => &self.command,
            Kind::Serial => &self.device,
            _ => &self.host,
        }
    }

    /// Divide «utente@host:porta» scritto tutto nel campo host.
    pub fn split_host(&mut self) {
        let text = self.host.trim();
        let rest = text.rsplit_once('@').map_or(text, |x| x.1);
        let port = rest.starts_with('[') && rest.contains("]:") || !rest.starts_with('[') && rest.matches(':').count() == 1;
        if !(port || rest.starts_with('[') || self.kind == Kind::Ssh && text.contains('@')) {
            return;
        }
        let Some(t) = Profile::parse_target(text) else { return };
        if port {
            self.port = t.port;
        }
        if !t.user.is_empty() {
            self.user = t.user;
        }
        self.host = t.host;
    }

    /// Accetta `utente@host:porta`, `[::1]:22` e un IPv6 nudo.
    pub fn parse_target(text: &str) -> Option<Profile> {
        let text = text.trim();
        let (user, rest) = match text.rsplit_once('@') {
            Some((u, r)) => (u.to_string(), r),
            None => (String::new(), text),
        };
        let (host, port) = if let Some(r) = rest.strip_prefix('[') {
            let (h, tail) = r.split_once(']')?;
            (h, if tail.is_empty() { 22 } else { tail.strip_prefix(':')?.parse().ok()? })
        } else if rest.matches(':').count() == 1 {
            let (h, p) = rest.split_once(':')?;
            (h, p.parse().ok()?)
        } else {
            (rest, 22)
        };
        if host.is_empty() || host.contains(char::is_whitespace) || port == 0 {
            return None;
        }
        Some(Profile { user, host: host.into(), port, ..Default::default() })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

/// Preferenze non segrete: restano in chiaro in `settings.json`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Codice della lingua; vuoto: quella del sistema.
    pub language: String,
    pub theme: ThemeChoice,
    /// Indice nella tavolozza DuckTerm. Zero conserva l’arancio originale.
    pub accent: u8,
    /// Quanto la finestra lascia vedere dietro, in centesimi.
    pub transparency: u8,
    /// Vuoto: lo schema Duck che segue il tema.
    pub scheme: String,
    pub font_size: f32,
    pub scrollback: usize,
    pub copy_on_select: bool,
    pub right_click_paste: bool,
    pub warn_multiline_paste: bool,
    /// Dalla shell comune, i comandi che cancellano o spengono si confermano.
    pub warn_risky: bool,
    /// Lo stesso per quelli dati da un agente.
    pub warn_risky_agents: bool,
    /// Spenta, gli agenti usano il loro gruppo senza chiedere niente, neppure per i comandi rischiosi.
    /// I gruppi in sola lettura o vietati restano tali.
    pub safe_mode: bool,
    /// Colora indirizzi, interfacce, percorsi ed esiti nel testo che non ha già un colore.
    pub tint: bool,
    /// Propone i comandi già dati mentre si scrive.
    pub suggest: bool,
    /// Il comando della shell locale. Vuoto: la più veloce fra quelle trovate.
    pub shell: String,
    /// Aprendo un gruppo, tutte le sue console insieme.
    pub grid: bool,
    /// Nell'esplora file, icone grandi affiancate invece dell'elenco.
    pub file_tiles: bool,
    /// Prompt di due righe e icone dei file nelle shell locali.
    pub dress: bool,
    /// Una goccia quando si apre una scheda e quando ci si collega.
    pub sounds: bool,
    /// Cerca le versioni nuove e le installa uscendo.
    pub update: bool,
    /// Ricollegarsi da soli quando la connessione cade.
    pub revive: bool,
    /// All'avvio, le schede di prima.
    pub reopen: bool,
    /// Il testo delle console resta da una volta all'altra, fino a `clear`.
    pub recall: bool,
    /// Dopo quanti minuti senza toccare niente la cassaforte si chiude. Zero: mai.
    pub lock_after: u32,
    /// Quanto resta aperta la cassaforte dopo aver chiuso DuckTerm.
    pub stay: crate::stay::Stay,
    /// Quanto è largo il cassetto dei file.
    pub drawer: f32,
    /// E con due pannelli affiancati.
    pub drawer_two: f32,
    /// Le cartelle preferite di questo computer.
    pub places: Vec<String>,
    /// Ogni connessione comincia con lo schermo pulito.
    pub clear: bool,
    /// Le nuove sessioni nascono private, anche dopo un riavvio.
    pub private_new: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: String::new(),
            theme: ThemeChoice::Dark,
            accent: 0,
            transparency: 0,
            scheme: String::new(),
            font_size: if cfg!(handheld) { 11.5 } else { 13.0 },
            scrollback: 10_000,
            copy_on_select: true,
            right_click_paste: false,
            warn_multiline_paste: true,
            warn_risky: true,
            warn_risky_agents: true,
            safe_mode: true,
            tint: true,
            suggest: true,
            shell: String::new(),
            grid: true,
            file_tiles: false,
            dress: true,
            sounds: true,
            update: true,
            revive: true,
            reopen: true,
            recall: true,
            lock_after: 0,
            stay: Default::default(),
            drawer: 340.0,
            drawer_two: 680.0,
            places: vec![],
            clear: false,
            private_new: false,
        }
    }
}

/// Mette `p` fra le connessioni salvate, al posto di `was`, quella che si stava modificando, o di
/// quella con lo stesso nome. Chi saltava da `was` continua a passarci.
pub fn put(list: &mut Vec<Profile>, p: Profile, was: Option<&str>) {
    let was = was.filter(|w| list.iter().any(|q| q.name == *w)).unwrap_or(&p.name).to_string();
    let name = p.name.clone();
    match list.iter_mut().find(|q| q.name == was) {
        Some(q) => *q = p,
        None => list.push(p),
    }
    if was != name && !was.is_empty() {
        list.iter_mut().filter(|q| q.jump == was).for_each(|q| q.jump.clone_from(&name));
    }
    list.sort_by_key(|q| q.name.to_lowercase());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_address_in_the_host_field_is_divided() {
        let of = |kind, host: &str| {
            let mut p = Profile { kind, host: host.into(), user: "io".into(), port: 7, ..Profile::default() };
            p.split_host();
            (p.user, p.host, p.port)
        };
        let is = |u: &str, h: &str, p| (u.to_string(), h.to_string(), p);
        assert_eq!(of(Kind::Ssh, " root@h:2222 "), is("root", "h", 2222));
        assert_eq!(of(Kind::Ssh, "h:22"), is("io", "h", 22));
        assert_eq!(of(Kind::Ssh, "root@h"), is("root", "h", 7));
        assert_eq!(of(Kind::Telnet, "h:2323"), is("io", "h", 2323));
        assert_eq!(of(Kind::Ssh, "[::1]:2222"), is("io", "::1", 2222));
        assert_eq!(of(Kind::Ssh, "fe80::22"), is("io", "fe80::22", 7));
    }

    #[test]
    fn saving_an_edited_connection_never_leaves_a_copy() {
        let made = |name: &str, jump: &str| Profile { name: name.into(), jump: jump.into(), ..Profile::default() };
        let names = |l: &[Profile]| l.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        let mut l = vec![made("bastione", ""), made("web", "bastione")];
        put(&mut l, made("ponte", ""), Some("bastione"));
        assert_eq!(names(&l), ["ponte", "web"]);
        assert_eq!(l[1].jump, "ponte");
        put(&mut l, Profile { port: 2222, ..made("web", "ponte") }, Some("web"));
        assert_eq!((l.len(), l[1].port), (2, 2222));
        put(&mut l, made("db", ""), None);
        // Cancellata intanto: si salva come nuova.
        put(&mut l, made("nas", ""), Some("sparita"));
        assert_eq!(names(&l), ["db", "nas", "ponte", "web"]);
    }

    #[test]
    fn targets() {
        let p = Profile::parse_target("root@srv01:2222").unwrap();
        assert_eq!((p.user.as_str(), p.host.as_str(), p.port), ("root", "srv01", 2222));
        let p = Profile::parse_target("[fe80::1]:2200").unwrap();
        assert_eq!((p.host.as_str(), p.port), ("fe80::1", 2200));
        assert_eq!(Profile::parse_target("fe80::1").unwrap().host, "fe80::1");
        assert!(Profile::parse_target("srv:abc").is_none());
        assert!(Profile::parse_target("").is_none());
    }

    #[test]
    fn ssh_credentials_do_not_cross_protocols() {
        let base = Profile { password: "fixture".into(), script: "fixture".into(), ..Profile::of(Kind::Ssh) };
        for kind in [Kind::Serial, Kind::Telnet, Kind::Raw] {
            let profile = Profile::of(kind).under(&base);
            assert!(profile.password.is_empty() && profile.script.is_empty());
        }
    }

    #[test]
    fn a_connection_takes_from_its_group_only_what_it_has_not() {
        let g = Profile {
            user: "root".into(),
            password: "g".into(),
            keepalive: 5,
            jump: "ponte".into(),
            forwards: vec![Forward { port: 1, ..Forward::default() }, Forward { port: 2, ..Forward::default() }],
            clear: true,
            ..Profile::default()
        };
        let p = Profile { host: "h".into(), forwards: vec![Forward { port: 2, target: "mio".into(), ..Forward::default() }], ..Profile::default() };
        let q = p.clone().under(&g);
        assert_eq!((q.user.as_str(), q.password.as_str(), q.keepalive, q.jump.as_str(), q.clear), ("root", "g", 5, "ponte", true));
        assert_eq!(q.forwards.iter().map(|f| (f.port, f.target.as_str())).collect::<Vec<_>>(), [(2, "mio"), (1, "127.0.0.1")]);
        // Una chiave sua non si accompagna alla password del gruppo, né un proxy suo al salto del gruppo.
        let q = Profile { user: "io".into(), key: "k".into(), way: Way::Socks, ..p.clone() }.under(&g);
        assert_eq!((q.user.as_str(), q.password.as_str(), q.way(), q.jump.as_str()), ("io", "", Way::Socks, ""));
        let alone = Profile { alone: true, ..p };
        assert!(alone.clone().under(&g) == alone);
    }

    #[test]
    fn debug_never_prints_secrets() {
        let p = Profile { host: "h".into(), password: "segreto".into(), ..Default::default() };
        assert!(!format!("{p:?}").contains("segreto"));
    }
}
