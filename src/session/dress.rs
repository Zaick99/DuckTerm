//! Il vestito delle shell locali: un prompt di due righe, il percorso e `❯`, e `ls` con le icone.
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

fn bash() -> String {
    let start = if cfg!(target_os = "macos") {
        // Il suo Terminale apre shell di login: è lì che si completa PATH.
        "[ -r /etc/profile ] && . /etc/profile\nfor f in ~/.bash_profile ~/.bash_login ~/.profile; do [ -r \"$f\" ] && { . \"$f\"; break; }; done\nunset f"
    } else {
        "[ -r ~/.bashrc ] && . ~/.bashrc"
    };
    format!(
        r#"{start}
{COLOUR}
[ -z "$STARSHIP_SHELL" ] && PS1='\n\[\e[2;36m\]\w\[\e[0m\]\n\[\e[38;5;208m\]❯\[\e[0m\] '
case "${{BASH_ALIASES[ls]}}" in *eza*|*exa*|*lsd*) ;; *) unalias ls 2>/dev/null
eval 'function ls {{ {LS} }}' ;;
esac
"#
    )
}

/// Letto al posto di `~/.zshenv`: rimette a posto ZDOTDIR, così zsh continua con i file
/// dell'utente, e si veste al primo prompt, quando quelli sono già stati letti.
fn zsh() -> String {
    format!(
        r#"if [[ -n "$DUCKTERM_ZDOTDIR" ]]; then export ZDOTDIR="$DUCKTERM_ZDOTDIR"; else unset ZDOTDIR; fi
unset DUCKTERM_ZDOTDIR
[[ -r "${{ZDOTDIR:-$HOME}}/.zshenv" ]] && source "${{ZDOTDIR:-$HOME}}/.zshenv"
if [[ -o interactive ]]; then
{COLOUR}
function _duck_ls {{ {LS} }}
function _duck_dress {{
  precmd_functions=(${{precmd_functions:#_duck_dress}})
  [[ -z "$STARSHIP_SHELL" ]] && PROMPT=$'\n%{{\e[2;36m%}}%~%{{\e[0m%}}\n%F{{208}}❯%f ' && RPROMPT=
  case "${{aliases[ls]}}" in *eza*|*exa*|*lsd*) ;; *) unalias ls 2>/dev/null; functions[ls]=$functions[_duck_ls] ;; esac
}}
typeset -ga precmd_functions
precmd_functions+=(_duck_dress)
fi
"#
    )
}

const FISH: &str = r#"
if not set -q STARSHIP_SHELL
  function fish_prompt; printf '\n\e[2;36m%s\e[0m\n%s❯%s ' (string replace -r '^'(string escape --style=regex -- $HOME)'(?=/|$)' '~' -- $PWD) (set_color ff8c1a) (set_color normal); end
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

const POWERSHELL: &str = "function prompt { $e=[char]27; $p=$PWD.Path; if ($p.StartsWith($HOME)) { $p='~'+$p.Substring($HOME.Length) }; \"`n$e[2;36m$p$e[0m`n$e[38;5;208m$([char]0x276F)$e[0m \" }";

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
        "fish" => parts.extend(["-C".into(), FISH.into()]),
        "cmd" => drop(env.insert("PROMPT".into(), "$_$E[2;36m$P$E[0m$_$E[38;5;208m❯$E[0m$S".into())),
        "powershell" | "pwsh" => parts.extend(["-NoExit".into(), "-EncodedCommand".into(), encoded(POWERSHELL)]),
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
    fn encoded_like_powershell() {
        assert_eq!(super::encoded("dir"), "ZABpAHIA");
        assert_eq!(super::encoded("ls"), "bABzAA==");
    }
}
