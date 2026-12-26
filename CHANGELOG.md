# DuckTerm Changelog

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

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

[0.1.0]: https://github.com/Zaick99/DuckTerm/releases/tag/v0.1.0
