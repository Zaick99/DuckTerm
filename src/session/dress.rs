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
/// Una funzione dell'utente con lo stesso nome resta la sua.
const WIRED: [&str; 4] = ["claude", "codex", "hermes", "gemini"];
const TIED: [&str; 2] = ["hermes", "gemini"];

fn first(program: &str, link: &str) -> String {
    if TIED.contains(&program) { link.replace('@', program) } else { String::new() }
}

/// Per le shell Unix. Lo stdin resta all'agente.
const TIE: &str = "\"$DUCKTERM_BIN\" --agent link @ </dev/null; ";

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
    let wired: String = WIRED.map(|a| format!("declare -F {a} >/dev/null || eval {}\n", sh(&format!("function {a} {{ {}command {a} {} \"$@\"; }}", first(a, TIE), args(a))))).concat();
    format!(
        r#"{start}
{COLOUR}
[ -z "$STARSHIP_SHELL" ] && _duck_gap=$'\n' _duck_n=0 PS1='${{_duck_gap:_duck_n++?0:1}}\[\e[2;36m\]\w\[\e[0m\]\n\[\e[38;5;208m\]❯\[\e[0m\] '
case "${{BASH_ALIASES[ls]}}" in *eza*|*exa*|*lsd*) ;; *) unalias ls 2>/dev/null
eval 'function ls {{ {LS} }}' ;;
esac
{wired}"#
    )
}

/// Letto al posto di `~/.zshenv`: rimette a posto ZDOTDIR, così zsh continua con i file
/// dell'utente, e si veste al primo prompt, quando quelli sono già stati letti.
fn zsh() -> String {
    let wired: String = WIRED.map(|a| format!("  (( $+functions[{a}] )) || functions[{a}]={}\n", sh(&format!("{}command {a} {} \"$@\"", first(a, TIE), args(a))))).concat();
    format!(
        r#"if [[ -n "$DUCKTERM_ZDOTDIR" ]]; then export ZDOTDIR="$DUCKTERM_ZDOTDIR"; else unset ZDOTDIR; fi
unset DUCKTERM_ZDOTDIR
[[ -r "${{ZDOTDIR:-$HOME}}/.zshenv" ]] && source "${{ZDOTDIR:-$HOME}}/.zshenv"
if [[ -o interactive ]]; then
{COLOUR}
function _duck_ls {{ {LS} }}
function _duck_dress {{
  precmd_functions=(${{precmd_functions:#_duck_dress}})
  [[ -z "$STARSHIP_SHELL" ]] && PROMPT=$'%{{\e[2;36m%}}%~%{{\e[0m%}}\n%F{{208}}❯%f ' && RPROMPT= && _duck_first=$PROMPT && preexec_functions+=(_duck_gap)
  case "${{aliases[ls]}}" in *eza*|*exa*|*lsd*) ;; *) unalias ls 2>/dev/null; functions[ls]=$functions[_duck_ls] ;; esac
{wired}}}
function _duck_gap {{
  preexec_functions=(${{preexec_functions:#_duck_gap}})
  [[ "$PROMPT" == "$_duck_first" ]] && PROMPT=$'\n'$PROMPT
}}
typeset -ga precmd_functions preexec_functions
precmd_functions+=(_duck_dress)
fi
"#
    )
}

const FISH: &str = r#"
if not set -q STARSHIP_SHELL
  set -g _duck_nl ''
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

const POWERSHELL: &str = "$global:DuckGap=0; function prompt { $e=[char]27; $p=$PWD.Path; if ($p.StartsWith($HOME)) { $p='~'+$p.Substring($HOME.Length) }; $n=if ($global:DuckGap) { [char]10 } else { '' }; $global:DuckGap=1; \"$n$e[2;36m$p$e[0m`n$e[38;5;208m$([char]0x276F)$e[0m \" }";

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
            let wired: String = WIRED.map(|a| format!("functions -q {a}; or function {a}; {}command {a} {} $argv; end\n", first(a, TIE), crate::agents::flags(a).iter().map(|f| q(f)).collect::<Vec<_>>().join(" "))).concat();
            parts.extend(["-C".into(), format!("{FISH}{wired}")]);
        }
        "cmd" => {
            env.insert("PROMPT".into(), "$E[2;36m$P$E[0m$_$E[38;5;208m❯$E[0m$S".into());
            // Le macro di doskey valgono solo per ciò che si scrive a mano: è quello che serve.
            let line = |a: &str| crate::agents::flags(a).iter().map(|f| format!(" \"{f}\"")).collect::<String>();
            if parts.len() == 1
                && let Some(f) = write("macros.txt", WIRED.map(|a| format!("{a}={}{a}{} $*\r\n", first(a, "start \"\" /b /wait \"%DUCKTERM_BIN%\" --agent link @ $T "), line(a))).concat())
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
    #[test]
    fn first_row_cmd() {
        let mut env = std::collections::HashMap::new();
        super::dress(&mut vec!["cmd.exe".into(), "/q".into()], &mut env);
        assert!(!env["PROMPT"].starts_with("$_"));
    }

    #[test]
    fn encoded_like_powershell() {
        assert_eq!(super::encoded("dir"), "ZABpAHIA");
        assert_eq!(super::encoded("ls"), "bABzAA==");
    }
}
