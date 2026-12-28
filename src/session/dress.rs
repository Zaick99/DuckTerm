//! Il vestito delle shell locali: un prompt di due righe, il percorso e `❯`, e `ls` con le icone.
//! Una riga vuota stacca il prompt da ciò che c'è sopra: il primo, in cima, non ne ha bisogno.
//! Il percorso è ciano attenuato: da questo la vista lo riconosce e lo disegna in piccolo.
//! Le configurazioni dell'utente si leggono comunque, e prima; nessun suo file viene toccato.

use std::collections::HashMap;
use std::path::Path;

use crate::store;

/// `ls` mostra le icone solo a schermo e solo con le opzioni che sa trattare.
const LS: &str = r#"
  if [ -t 1 ] && [ -x "$DUCKTERM_BIN" ]; then
    local a
    for a in "$@"; do
      case "$a" in
        -a|-A|-1|--) ;;
        -*) command ls $_duck_colour "$@"; return ;;
      esac
    done
    "$DUCKTERM_BIN" --ls "$@"
  else
    command ls "$@"
  fi
"#;

const COLOUR: &str = if cfg!(target_os = "macos") { "_duck_colour=-G" } else { "_duck_colour=--color=auto" };

/// Scritti a mano trovano DuckTerm come quelli aperti dalla pagina del +: ai primi due lo si dice
/// negli argomenti, gli altri si collegano prima, una volta (`agents::link`).
/// Una funzione dell'utente con lo stesso nome resta la sua, e su Unix passa comunque dagli script di `shim`.
const WIRED: [&str; 4] = ["claude", "codex", "hermes", "gemini"];
const TIED: [&str; 2] = ["hermes", "gemini"];

fn first(program: &str, link: &str) -> String {
    if TIED.contains(&program) { link.replace('@', program) } else { String::new() }
}

/// Per le shell Unix. Lo stdin resta all'agente.
const TIE: &str = "\"$DUCKTERM_BIN\" --agent link @ </dev/null; ";

/// Un programma con lo stesso nome dell'agente, da mettere in cima a PATH: così lo trovano anche gli
/// alias, le funzioni e gli script dell'utente. Si toglie da PATH e avvia quello vero.
fn shim(program: &str) -> String {
    format!(
        r#"#!/bin/sh
# DuckTerm: starts {program} with the tools of the tab group.
real=$DUCKTERM_REAL here=${{0%/*}} path= old=$IFS
unset DUCKTERM_REAL
set -f; IFS=:
for d in $PATH; do [ "$d" = "$here" ] || path=${{path:+$path:}}$d; done
IFS=$old; set +f
PATH=$path; export PATH
[ -x "$real" ] || real=$(command -v {program}) || {{ echo "{program}: command not found" >&2; exit 127; }}
{}exec "$real" {} "$@"
"#,
        if TIED.contains(&program) { format!("[ -x \"$DUCKTERM_BIN\" ] && {}\n", TIE.replace('@', program).trim_end_matches("; ")) } else { String::new() },
        args(program)
    )
}

/// Gli script degli agenti installati, e la loro cartella.
#[cfg(unix)]
fn shims(dir: &Path) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).ok()?;
    for a in WIRED {
        let at = bin.join(a);
        if !crate::agents::found().iter().any(|f| f.0 == a) {
            let _ = std::fs::remove_file(&at);
            continue;
        }
        let text = shim(a);
        if !std::fs::read_to_string(&at).is_ok_and(|old| old == text) {
            // Intero o niente: un'altra scheda può averlo in uso.
            let new = bin.join(format!(".{a}.{}", std::process::id()));
            std::fs::write(&new, text).ok()?;
            std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).ok()?;
            std::fs::rename(&new, &at).ok()?;
        }
    }
    Some(bin.display().to_string())
}

/// Per bash e zsh, dopo i file dell'utente. Un alias col percorso intero scavalcherebbe PATH: gli si
/// dice di passare da noi, e il resto dell'alias resta com'è.
const SHIMS: &str = r#"
if [ -d "$DUCKTERM_SHIMS" ]; then
  export PATH="$DUCKTERM_SHIMS:$PATH"
  for _duck_a in claude codex hermes gemini; do
    [ -x "$DUCKTERM_SHIMS/$_duck_a" ] || continue
    _duck_v=$(alias "$_duck_a" 2>/dev/null) || continue
    eval "_duck_v=${_duck_v#*=}"
    _duck_w=${_duck_v%% *}
    case "$_duck_w" in */"$_duck_a") alias "$_duck_a=DUCKTERM_REAL=$_duck_w $_duck_a${_duck_v#"$_duck_w"}" ;; esac
  done
  unset _duck_a _duck_v _duck_w
fi
"#;

fn sh(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn args(program: &str) -> String {
    crate::agents::flags(program).iter().map(|f| sh(f)).collect::<Vec<_>>().join(" ")
}

fn bash() -> String {
    let start = if cfg!(target_os = "macos") {
        // Il suo Terminale apre shell di login: è lì che si completa PATH.
        "[ -r /etc/profile ] && . /etc/profile\nfor f in ~/.bash_profile ~/.bash_login ~/.profile; do [ -r \"$f\" ] && { . \"$f\"; break; }; done\nunset f"
    } else {
        "[ -r ~/.bashrc ] && . ~/.bashrc"
    };
    let wired: String = WIRED.map(|a| format!("[ -x \"$DUCKTERM_SHIMS/{a}\" ] || declare -F {a} >/dev/null || eval {}\n", sh(&format!("function {a} {{ {}command {a} {} \"$@\"; }}", first(a, TIE), args(a))))).concat();
    format!(
        r#"{start}
{COLOUR}
[ -z "$STARSHIP_SHELL" ] && _duck_gap=$'\n' _duck_n=0 PS1='${{_duck_gap:_duck_n++?0:1}}\[\e[2;36m\]\w\[\e[0m\]\n\[\e[38;5;208m\]❯\[\e[0m\] '
case "${{BASH_ALIASES[ls]}}" in *eza*|*exa*|*lsd*) ;; *) unalias ls 2>/dev/null
eval 'function ls {{ {LS} }}' ;;
esac
{SHIMS}{wired}"#
    )
}

/// Letto al posto di `~/.zshenv`: rimette a posto ZDOTDIR, così zsh continua con i file
/// dell'utente, e si veste al primo prompt, quando quelli sono già stati letti.
fn zsh() -> String {
    let wired: String = WIRED.map(|a| format!("  [[ -x $DUCKTERM_SHIMS/{a} ]] || (( $+functions[{a}] )) || functions[{a}]={}\n", sh(&format!("{}command {a} {} \"$@\"", first(a, TIE), args(a))))).concat();
    format!(
        r#"if [[ -n "$DUCKTERM_ZDOTDIR" ]]; then export ZDOTDIR="$DUCKTERM_ZDOTDIR"; else unset ZDOTDIR; fi
unset DUCKTERM_ZDOTDIR
[[ -r "${{ZDOTDIR:-$HOME}}/.zshenv" ]] && source "${{ZDOTDIR:-$HOME}}/.zshenv"
if [[ -o interactive ]]; then
{COLOUR}
function _duck_ls {{ {LS} }}
function _duck_dress {{
  precmd_functions=(${{precmd_functions:#_duck_dress}})
  preexec_functions=(${{preexec_functions:#_duck_dress}})
  [[ -z "$STARSHIP_SHELL" ]] && PROMPT=$'%{{\e[2;36m%}}%~%{{\e[0m%}}\n%F{{208}}❯%f ' && RPROMPT= && _duck_first=$PROMPT && preexec_functions+=(_duck_gap)
  case "${{aliases[ls]}}" in *eza*|*exa*|*lsd*) ;; *) unalias ls 2>/dev/null; functions[ls]=$functions[_duck_ls] ;; esac
{SHIMS}{wired}}}
function _duck_gap {{
  preexec_functions=(${{preexec_functions:#_duck_gap}})
  [[ "$PROMPT" == "$_duck_first" ]] && PROMPT=$'\n'$PROMPT
}}
typeset -ga precmd_functions preexec_functions
precmd_functions+=(_duck_dress)
# Chi azzera i primi di solito lascia i secondi: tardi per il prompt, in tempo per PATH.
preexec_functions+=(_duck_dress)
fi
"#
    )
}

const FISH: &str = r#"
if not set -q STARSHIP_SHELL
  function _duck_gap --on-event fish_preexec; set -g _duck_nl \n; functions -e _duck_gap; end
  function fish_prompt; printf '%s\e[2;36m%s\e[0m\n%s❯%s ' "$_duck_nl" (string replace -r '^'(string escape --style=regex -- $HOME)'(?=/|$)' '~' -- $PWD) (set_color ff8c1a) (set_color normal); end
  function fish_right_prompt; end
end
if not functions ls 2>/dev/null | string match -qr 'eza|exa|lsd'
  function ls
    if isatty stdout; and test -x "$DUCKTERM_BIN"; and not string match -qrv '^(-a|-A|-1|--|[^-].*)$' -- $argv
      $DUCKTERM_BIN --ls $argv
    else
      command ls $argv
    end
  end
end
"#;

const POWERSHELL: &str = "function prompt { $e=[char]27; $p=$PWD.Path; if ($p.StartsWith($HOME)) { $p='~'+$p.Substring($HOME.Length) }; $n=if ($global:DuckGap) { [char]10 } else { '' }; $global:DuckGap=1; \"$n$e[2;36m$p$e[0m`n$e[38;5;208m$([char]0x276F)$e[0m \" }";

/// Aggiunge argomenti e variabili alla shell che si sta per avviare. Se qualcosa non riesce,
/// la shell parte com'è.
pub fn dress(parts: &mut Vec<String>, env: &mut HashMap<String, String>) {
    let Some(name) = parts.first().and_then(|p| Path::new(p).file_stem()).map(|s| s.to_string_lossy().to_lowercase()) else { return };
    if let Ok(me) = std::env::current_exe() {
        env.insert("DUCKTERM_BIN".into(), me.display().to_string());
    }
    let dir = store::dir().join("shell");
    let write = |file: &str, text: String| -> Option<String> {
        let at = dir.join(file);
        if std::fs::read_to_string(&at).is_ok_and(|old| old == text) {
            return Some(at.display().to_string());
        }
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&at, text).ok()?;
        Some(at.display().to_string())
    };
    #[cfg(unix)]
    if let Some(b) = shims(&dir) {
        env.insert("DUCKTERM_SHIMS".into(), b);
    }
    match name.as_str() {
        "bash" if cfg!(unix) => {
            if let Some(f) = write("bashrc", bash()) {
                parts.truncate(1);
                parts.extend(["--rcfile".into(), f]);
            }
        }
        "zsh" if cfg!(unix) => {
            if write(".zshenv", zsh()).is_some() {
                if let Ok(z) = std::env::var("ZDOTDIR") {
                    env.insert("DUCKTERM_ZDOTDIR".into(), z);
                }
                env.insert("ZDOTDIR".into(), dir.display().to_string());
            }
        }
        "fish" => {
            // Dentro gli apici fish legge anche `\\`.
            let q = |s: &str| format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"));
            let wired: String = WIRED.map(|a| format!("test -x \"$DUCKTERM_SHIMS/{a}\"; or functions -q {a}; or function {a}; {}command {a} {} $argv; end\n", first(a, TIE), crate::agents::flags(a).iter().map(|f| q(f)).collect::<Vec<_>>().join(" "))).concat();
            parts.extend(["-C".into(), format!("{FISH}\ntest -d \"$DUCKTERM_SHIMS\"; and set -gx PATH $DUCKTERM_SHIMS $PATH\n{wired}")]);
        }
        "cmd" => {
            env.insert("PROMPT".into(), "$_$E[2;36m$P$E[0m$_$E[38;5;208m❯$E[0m$S".into());
            // Le macro di doskey valgono solo per ciò che si scrive a mano: è quello che serve.
            let line = |a: &str| crate::agents::flags(a).iter().map(|f| format!(" \"{f}\"")).collect::<String>();
            if let Some(f) = write("macros.txt", WIRED.map(|a| format!("{a}={}{a}{} $*\r\n", first(a, "start \"\" /b /wait \"%DUCKTERM_BIN%\" --agent link @ $T "), line(a))).concat())
                && parts.len() == 1
            {
                parts.push(format!("/k doskey /macrofile=\"{f}\""));
            }
        }
        "powershell" | "pwsh" => {
            let line = |a: &str| crate::agents::flags(a).iter().map(|f| format!(" '{}'", f.replace('\'', "''"))).collect::<String>();
            let wired = WIRED.map(|a| format!("; if (-not (Test-Path function:{a})) {{ function global:{a} {{ {}& (Get-Command {a} -CommandType Application,ExternalScript -ErrorAction Stop | Select-Object -First 1){} @args }} }}", first(a, "& $env:DUCKTERM_BIN --agent link @ | Out-Null; "), line(a))).concat();
            parts.extend(["-NoExit".into(), "-EncodedCommand".into(), encoded(&format!("{POWERSHELL}{wired}"))]);
        }
        _ => {}
    }
}

/// Base64 di UTF-16LE: è la forma in cui PowerShell accetta un comando senza problemi di virgolette.
fn encoded(s: &str) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            out.push(if i <= c.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// Alias, funzioni e plugin dell'utente non devono tagliare fuori DuckTerm, e restano i suoi.
    #[test]
    #[cfg(unix)]
    fn agents_are_found_whatever_the_user_did() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::{Command, Stdio};
        let dir = std::env::temp_dir().join(format!("duckterm-dress-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (real, shims, home) = (dir.join("real dir"), dir.join("shims"), dir.join("home"));
        for d in [&real, &shims, &home] {
            std::fs::create_dir_all(d).unwrap();
        }
        let put = |at: std::path::PathBuf, text: &str| {
            std::fs::write(&at, text).unwrap();
            std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        put(real.join("claude"), "#!/bin/sh\necho \"CLAUDE $*\"\n");
        put(real.join("hermes"), "#!/bin/sh\necho \"HERMES $*\"\n");
        put(home.join("claude"), "#!/bin/sh\necho \"CASA $*\"\n");
        put(dir.join("duck"), "#!/bin/sh\necho \"LINK $*\"\n");
        for a in ["claude", "hermes"] {
            put(shims.join(a), &super::shim(a));
        }
        std::fs::write(dir.join(".zshenv"), super::zsh()).unwrap();
        std::fs::write(dir.join("bashrc"), super::bash()).unwrap();
        let cases = [
            ("", "CLAUDE"),
            ("alias claude='claude --mia'", "CLAUDE"),
            ("alias claude=~/claude", "CASA"),
            ("alias claude=\"$HOME/claude --mia\"", "CASA"),
            ("claude() { command claude --mia \"$@\"; }", "CLAUDE"),
            ("precmd_functions=()", "CLAUDE"),
        ];
        for (rc, who) in cases {
            for f in [".zshrc", ".bashrc", ".bash_profile"] {
                std::fs::write(home.join(f), format!("{rc}\n")).unwrap();
            }
            for shell in ["zsh", "bash"] {
                let mut c = Command::new(shell);
                c.env_clear().env("HOME", &home).env("PATH", format!("{}:/usr/bin:/bin", real.display())).env("TERM", "dumb");
                c.env("DUCKTERM_SHIMS", &shims).env("DUCKTERM_BIN", dir.join("duck"));
                // Da stdin una riga alla volta, come a mano: gli alias valgono dalla riga dopo.
                if shell == "zsh" { c.env("ZDOTDIR", &dir).arg("-i") } else { c.arg("--rcfile").arg(dir.join("bashrc")).arg("-i") };
                let Ok(mut p) = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { continue };
                std::io::Write::write_all(&mut p.stdin.take().unwrap(), b"claude ciao\nhermes ciao\nexit\n").unwrap();
                let out = String::from_utf8_lossy(&p.wait_with_output().unwrap().stdout).into_owned();
                let line = out.lines().find(|l| l.contains(&format!("{who} "))).unwrap_or_else(|| panic!("{shell}, {rc}: {out}"));
                assert_eq!(line.matches("--mcp-config=").count(), 1, "{shell}, {rc}: {out}");
                assert!(line.contains(" ciao") && line.contains("--mia") == rc.contains("--mia"), "{shell}, {rc}: {out}");
                assert!(out.contains("LINK --agent link hermes") && out.contains("HERMES ciao"), "{shell}, {rc}: {out}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn encoded_like_powershell() {
        assert_eq!(super::encoded("dir"), "ZABpAHIA");
        assert_eq!(super::encoded("ls"), "bABzAA==");
    }
}
