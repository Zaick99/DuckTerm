# DuckTerm Changelog

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.2.0] - 2026-12-26

**A new look, black or white and little else: one thin bar, files with their icons, rounded buttons, soft sounds, and it updates itself.**

### Added

- **Files with their icons.** In the shells of this computer the folder stands in small above an orange
  `❯`, and `ls` draws an icon for every file. Your own configuration is never modified, and **Prompt e
  file con le icone** turns it off. On Windows only the prompt changes.
- **Symbols built in.** The prompts and the `eza` of a remote server show their icons too, with no
  font to install.
- **Automatic updates.** Once a day DuckTerm asks GitHub for a newer version, downloads it, checks its
  SHA-256 and installs it when you close the window, or at once with **Aggiorna**. The `.deb` asks
  for the administrator password; on Android the button opens the download page. **Aggiornamenti
  automatici** turns it off.
- **Save while you connect.** **Salva la connessione con le credenziali**, next to **Apri**, keeps the
  connection and its password in the encrypted vault in one step. Telnet, serial and TCP have user
  and password too, typed when the device asks for them, once only.
- **472 icons instead of 240**: Zabbix, NetBird, Pangolin, Nagios, Wazuh, Aruba, Meraki, Entra ID, Exchange,
  Keycloak, GLPI and many more, in sections by use.
- **The window comes back as you left it**: size, position and maximized state.
- **`clear` in the console of a group** empties its output, without sending anything to the machines.
- **Soft sounds.** A light tap on clicks, and when a tab opens, closes or connects; typing stays
  silent. **Suoni** turns them off.

### Changed

- **One bar, part of the window.** The title bar of the system and the bar at the bottom are gone: the
  logo on the left, tabs and groups, then the menu **☰**, the orange **+** and the settings, next to the
  buttons of the window. Its empty part moves the window. **Nuova connessione** is no longer a tab. The state of a session and its encryption are in the tip of its tab, and
  **Scambio classico** appears in the bar when an SSH connection is not post-quantum.
- **Pure black, or white.** No blue in the background, rounded buttons, the dark theme by default.
- **The same fonts on every system.** Special Gothic for the interface, Martian Mono, with a real
  bold, for the terminal.
- **A new logo.** One colour, with an orange eye.

## [0.1.0] - 2026-12-26

**The first release: a fast terminal with groups, panes to drag and a post-quantum vault, for Windows, macOS, Linux and Android.**

### Added

- **Split by dragging.** Tabs and panes are reordered, split, swapped, resized, enlarged and
  detached with the mouse alone; the destination lights up before the drop.
- **Groups of shells.** One command runs on every machine of a group and the common shell shows
  only the ones with a match; pagers go on by themselves and dangerous commands ask first.
- **Ten consoles on one screen.** Opening a group lays all its machines out in a grid above the common
  shell, and one command runs on all of them; **Solo errori** gathers their error lines.
- **One plain console for the answers.** Every line starts with the name of the machine that wrote it.
- **Colours for what matters.** IP and MAC addresses, interfaces, paths and outcomes stand out on
  any device, with nothing to install there.
- **Suggestions from your own commands.** They appear while typing, the right arrow accepts, and they are
  stored encrypted.
- **One page for the settings.** The wheel at the bottom left opens it; the bar at the top is only for tabs and
  groups.
- **Disconnect and reconnect a group.** **Disconnetti** closes every session and keeps the tabs,
  **Ricollega** opens them again with one click.
- **SSH, Telnet, TCP, serial and local shells.** Keys, agent, jump hosts, port forwarding, login
  scripts, import from `~/.ssh/config`. No serial ports on Android.
- **A post-quantum vault.** Connections and passwords are encrypted with ML-KEM-1024 and X25519
  together, behind one password (Argon2id); SSH prefers a post-quantum key exchange.
- **240 icons for tabs.** Operating systems, network brands and applications, with a search.
- **Light and dark, squared.** The theme follows the system; the terminal has the colour schemes
  of Tabby.

[0.2.0]: https://github.com/Zaick99/DuckTerm/releases/tag/v0.2.0
[0.1.0]: https://github.com/Zaick99/DuckTerm/releases/tag/v0.1.0
