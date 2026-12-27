#!/usr/bin/env python3
"""The icons a tab can wear: assets/icons.png (white on transparent, 64 px cells, 16 per row),
src/icons.txt (names and colours, same order; no colour = drawn in its own) and assets/icons-credits.md.

    npm pack simple-icons devicon lucide-static      # unpack each into <dir>/<name>
    git clone https://github.com/homarr-labs/dashboard-icons   # into <dir>/dashboard-icons
    python tools/make_glyphs.py <dir>                # needs cairosvg and Pillow

Sources: Simple Icons (CC0), Devicon (MIT), Lucide (ISC), Dashboard Icons (Apache-2.0, `~name`). Marks whose own licence forbids
commercial use, is GPL or is a private text are left out.
"""
import io
import json
import sys
from pathlib import Path

import cairosvg
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
CELL, INNER, COLS = 64, 56, 16
OK = {"CC0-1.0", "MIT", "ISC", "BSD-3-Clause", "Apache-2.0", "CC-BY-3.0", "CC-BY-4.0", "CC-BY-SA-2.5", "CC-BY-SA-3.0", "CC-BY-SA-4.0"}
# Devicon: which drawing reads well in one colour, title and colour.
DEVICON = {
    "windows": ("windows8/windows8-original", "Windows", "0078D4"),
    "windows11": ("windows11/windows11-original", "Windows 11", "0078D4"),
    "fedora": ("fedora/fedora-plain", "Fedora", "51A2DA"),
    "netbox": ("netbox/netbox-plain", "NetBox", "00857D"),
    "hyperv": ("hyperv/hyperv-plain", "Hyper-V", "0078D4"),
    "amazonwebservices": ("amazonwebservices/amazonwebservices-plain", "Amazon Web Services", "FF9900"),
    "azure": ("azure/azure-plain", "Azure", "0078D4"),
    "oracle": ("oracle/oracle-original", "Oracle", "EA1B22"),
    "couchdb": ("couchdb/couchdb-plain", "CouchDB", "E42528"),
    "microsoftsqlserver": ("microsoftsqlserver/microsoftsqlserver-plain", "SQL Server", "CC2927"),
    "memcached": ("memcached/memcached-plain", "Memcached", "2D9A93"),
    "sonarqube": ("sonarqube/sonarqube-line", "SonarQube", "4E9BCD"),
    "powershell": ("powershell/powershell-plain", "PowerShell", "5391FE"),
}
GENERIC = {
    "server": "Server", "server-cog": "Server gestito", "hard-drive": "Disco", "database": "Database", "router": "Router",
    "network": "Switch", "ethernet-port": "Porta di rete", "shield": "Sicurezza", "brick-wall-fire": "Firewall", "wifi": "Wi-Fi",
    "radio-tower": "Antenna", "cloud": "Cloud", "laptop": "Portatile", "monitor": "Computer", "smartphone": "Telefono cellulare",
    "printer": "Stampante", "camera": "Telecamera", "phone": "Telefono", "cpu": "Processore", "terminal": "Terminale",
    "globe": "Web", "mail": "Posta", "folder": "File", "lock": "Lucchetto", "key": "Chiave", "house": "Casa",
    "building-2": "Sede", "factory": "Fabbrica", "flask-conical": "Prove", "bug": "Debug", "star": "Stella", "heart": "Cuore",
    "zap": "Fulmine", "flag": "Bandiera", "triangle-alert": "Produzione", "user": "Utente", "users": "Utenti", "wrench": "Manutenzione",
    "cable": "Cavo", "usb": "USB", "plug": "Presa", "battery": "Batteria", "thermometer": "Temperatura", "tv": "Schermo",
    "gamepad-2": "Giochi", "joystick": "Joystick", "swords": "Spade", "pickaxe": "Piccone", "castle": "Castello", "skull": "Teschio",
    "dices": "Dadi", "trophy": "Trofeo", "magnet": "Magnete", "download": "Download", "film": "Film", "music": "Musica", "bot": "Bot", "container": "Container", "boxes": "Nodi", "layers": "Stack", "server-nas": "NAS",
    "database-backup": "Backup", "brain-circuit": "Modello IA",
}
# Our own, 24x24 with 2 px strokes like Lucide: `+name`.
DRAWN = {
    # No mark under a free enough licence: a sign of our own, not their logo.
    "deluge": ("Deluge", '<path d="M12 2.500C9 7 5.500 10.500 5.500 15a6.500 6.500 0 0 0 13 0C18.500 10.500 15 7 12 2.500ZM9 15.500a3 3 0 0 0 3 3"/>', "4C7FD0"),
    "ark": ("ARK: Survival", '<path d="M12 2 3 21M12 2l9 19M6.500 14.500 12 10.500l5.500 4M12 10.500V21"/>', "3FB6C6"),
    "rust-game": ("Rust (gioco)", '<path d="M5 21V3h8.500a4.800 4.800 0 0 1 0 9.600H5M12 12.600 19 21M2 8h2M2 16h2M20 5h2"/>', "CD412B"),
    "cluster": ("Cluster", '<circle cx="12" cy="12" r="3"/><circle cx="12" cy="3.5" r="2"/><circle cx="4.6" cy="16.3" r="2"/><circle cx="19.4" cy="16.3" r="2"/>'
                '<path d="M12 5.5V9M9.4 13.5l-3 1.8M14.6 13.5l3 1.8M6 7.5a8.6 8.6 0 0 0-2.4 5M18 7.5a8.6 8.6 0 0 1 2.4 5M8 20a8.8 8.8 0 0 0 8 0"/>'),
    "nodes": ("Cluster di server", '<rect x="8" y="2" width="8" height="6" rx="1"/><rect x="2" y="16" width="8" height="6" rx="1"/><rect x="14" y="16" width="8" height="6" rx="1"/>'
              '<path d="M12 8v4M6 16v-4h12v4M11 5h.01M5 19h.01M17 19h.01"/>'),
    "hypervisor": ("Hypervisor", '<rect x="2" y="17" width="20" height="5" rx="1"/><path d="M6 19.5h.01M10 19.5h8"/><rect x="2" y="2" width="8.5" height="11" rx="1"/><rect x="13.5" y="2" width="8.5" height="11" rx="1"/>'
                   '<path d="M2 6h8.5M13.5 6H22"/>'),
    "vm": ("Macchina virtuale", '<path d="M7 2H4a2 2 0 0 0-2 2v3M17 2h3a2 2 0 0 1 2 2v3M7 22H4a2 2 0 0 1-2-2v-3M17 22h3a2 2 0 0 0 2-2v-3"/><rect x="6" y="7" width="12" height="8" rx="1"/><path d="M12 15v3M9 18h6"/>'),
    "rack": ("Armadio rack", '<rect x="4" y="2" width="16" height="20" rx="1.5"/><path d="M4 7h16M4 12h16M4 17h16M8 4.5h.01M8 9.5h.01M8 14.5h.01M8 19.5h.01M12 4.5h4M12 9.5h4M12 14.5h4M12 19.5h4"/>'),
    "nas-2": ("NAS a due dischi", '<rect x="4" y="2" width="16" height="20" rx="2"/><rect x="7.5" y="5.5" width="3.5" height="10" rx=".5"/><rect x="13" y="5.5" width="3.5" height="10" rx=".5"/><path d="M8 19h.01M12 19h4"/>'),
    "nas-4": ("NAS a quattro dischi", '<rect x="2" y="3" width="20" height="18" rx="2"/><path d="M6.5 7v7M10.2 7v7M13.8 7v7M17.5 7v7M6 17.5h.01M10 17.5h8"/>'),
    "san": ("Storage SAN", '<ellipse cx="12" cy="4.5" rx="8" ry="2.5"/><path d="M4 4.5v5c0 1.4 3.6 2.5 8 2.5s8-1.1 8-2.5v-5M12 12v4M5 20v-1a3 3 0 0 1 3-3h8a3 3 0 0 1 3 3v1M12 16v4M5 21.5h.01M12 21.5h.01M19 21.5h.01"/>'),
    "balancer": ("Bilanciatore", '<circle cx="12" cy="4.5" r="2.5"/><path d="M12 7v13M12 11c0 3-7 2-7 6v3M12 11c0 3 7 2 7 6v3M3 18l2 2.500 2-2.500M10 18l2 2.500 2-2.500M17 18l2 2.500 2-2.500"/>'),
}


# Dashboard Icons: titles that the file name does not give.
TITLES = {
    "7-days-to-die": "7 Days to Die", "amp": "AMP (CubeCoders)", "dayz": "DayZ", "dont-starve-together": "Don't Starve Together", "garrys-mod": "Garry's Mod",
    "foundry-vtt": "Foundry VTT", "linuxgsm": "LinuxGSM", "crafty-controller": "Crafty Controller", "pufferpanel": "PufferPanel", "playit-gg": "playit.gg",
    "gamevault": "GameVault", "flaresolverr": "FlareSolverr", "nzbget": "NZBGet", "sabnzbd": "SABnzbd", "nzbhydra2": "NZBHydra2", "rutorrent": "ruTorrent",
    "qui": "qui", "slskd": "slskd", "metube": "MeTube", "rdt-client": "RDT-Client", "jdownloader": "JDownloader", "jellyseerr": "Jellyseerr", "autobrr": "autobrr",
    "ersatztv": "ErsatzTV", "romm": "RomM", "calibre-web": "Calibre-Web", "pyload": "pyLoad",
    "hermes-agent-alt": "Hermes", "librechat": "LibreChat", "localai": "LocalAI", "open-webui": "Open WebUI", "invoke-ai": "InvokeAI",
    "kimi-ai": "Kimi", "openclaw": "OpenClaw", "ugreen": "UGREEN", "casaos": "CasaOS", "xigmanas": "XigmaNAS", "wd-mycloud": "WD My Cloud", "umbrel": "umbrelOS",
    "check-point": "Check Point", "xen-orchestra": "Xen Orchestra",
    "unifi": "UniFi", "hpe": "HPE", "powerdns": "PowerDNS", "coredns": "CoreDNS", "netbird": "NetBird", "openziti": "OpenZiti",
    "guacamole": "Apache Guacamole", "jumpserver": "JumpServer", "tacticalrmm": "Tactical RMM", "idrac": "Dell iDRAC", "ilo": "HPE iLO",
    "librenms": "LibreNMS", "prtg": "PRTG", "solarwinds": "SolarWinds", "signoz": "SigNoz", "crowdsec": "CrowdSec",
    "crowdstrike": "CrowdStrike", "freeipa": "FreeIPA", "openldap": "OpenLDAP", "lldap": "LLDAP", "entra-id": "Entra ID (Active Directory)",
    "vmware-esxi": "VMware ESXi", "xcp-ng": "XCP-ng", "ibm": "IBM", "ispconfig": "ISPConfig", "awx": "AWX", "woodpecker-ci": "Woodpecker CI",
    "azure-devops": "Azure DevOps", "nexus": "Sonatype Nexus", "openai": "OpenAI", "mediawiki": "MediaWiki", "powerbi": "Power BI",
    "pgadmin": "pgAdmin", "microsoft-exchange": "Exchange", "microsoft-sharepoint": "SharePoint", "3cx": "3CX", "freepbx": "FreePBX",
    "glpi": "GLPI", "osticket": "osTicket", "itop": "iTop", "wikijs": "Wiki.js", "dokuwiki": "DokuWiki", "apc": "APC", "cups": "CUPS",
}

# Coloured marks with black or white parts, which would vanish on one of the two themes: there they turn grey.
GREY = {"linuxgsm", "nzbhydra2", "qui", "rockstor", "hpe", "ilo", "zitadel", "kasm", "nexus", "itop", "librenms", "linode", "headscale"}


def grey(cell):
    px = []
    for r, g, b, a in cell.get_flattened_data():
        hi, lo = max(r, g, b), min(r, g, b)
        px.append((138, 138, 138, a) if hi - lo < 40 and (hi < 90 or lo > 215) else (r, g, b, a))
    cell.putdata(px)
    return cell


def draw(svg):
    """From the text of an SVG or the path of a PNG."""
    file = svg if isinstance(svg, Path) else io.BytesIO(cairosvg.svg2png(bytestring=svg.encode(), output_width=512, output_height=512))
    im = Image.open(file).convert("RGBA")
    im = im.crop(im.getchannel("A").getbbox())
    k = INNER / max(im.size)
    im = im.resize((max(1, round(im.width * k)), max(1, round(im.height * k))), Image.LANCZOS)
    cell = Image.new("RGBA", (CELL, CELL), (255, 255, 255, 0))
    cell.paste(im, ((CELL - im.width) // 2, (CELL - im.height) // 2))
    return cell


def single(cell):
    """The colour of a drawing that has only one, else None."""
    px = [p for p in cell.get_flattened_data() if p[3] > 200]
    mean = [sum(p[i] for p in px) / len(px) for i in range(3)]
    far = sum(max(abs(p[i] - mean[i]) for i in range(3)) > 40 for p in px)
    return None if far > len(px) * 0.03 else "%02X%02X%02X" % tuple(round(v) for v in mean)


def raster(svg):
    im = Image.open(io.BytesIO(cairosvg.svg2png(bytestring=svg.encode(), output_width=512, output_height=512))).convert("RGBA")
    a = im.getchannel("A")
    a = a.crop(a.getbbox())
    k = INNER / max(a.size)
    a = a.resize((max(1, round(a.width * k)), max(1, round(a.height * k))), Image.LANCZOS)
    cell = Image.new("L", (CELL, CELL), 0)
    cell.paste(a, ((CELL - a.width) // 2, (CELL - a.height) // 2))
    return cell


def main():
    src = Path(sys.argv[1])
    listed = json.loads((src / "simple-icons/data/simple-icons.json").read_text())
    info = {x["slug"]: x for x in listed}
    cells, rows, credits, seen = [], [], [], set()
    for line in (ROOT / "tools/glyphs.txt").read_text().splitlines():
        if line.startswith("@"):
            rows.append(line)
            continue
        for w in line.split():
            if w in seen:
                sys.exit(f"{w} twice")
            seen.add(w)
            if w.startswith("="):
                w = w[1:]
                svg, title, colour = (src / f"lucide-static/icons/{w}.svg").read_text().replace("currentColor", "#fff"), GENERIC[w], "FF9F2E"
            elif w.startswith("+"):
                w = w[1:]
                title, body, *own = DRAWN[w]
                svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{body}</svg>'
                colour = own[0] if own else "FF9F2E"
            elif w.startswith("~"):
                w = w[1:]
                title = TITLES.get(w, w.replace("-", " ").title())
                svg = src / f"dashboard-icons/svg/{w}.svg"
                cell = draw(svg.read_text() if svg.exists() else src / f"dashboard-icons/png/{w}.png")
                if w in GREY:
                    cell = grey(cell)
                colour = single(cell) or ""
                cells.append(cell.getchannel("A") if colour else cell)
                rows.append(f"{w}|{title}|{colour}")
                continue
            elif w in DEVICON:
                f, title, colour = DEVICON[w]
                svg = (src / f"devicon/icons/{f}.svg").read_text()
            else:
                x = info[w]
                lic = x.get("license", {"type": "CC0-1.0"})["type"]
                if lic not in OK:
                    sys.exit(f"{w}: licence {lic}")
                if lic != "CC0-1.0":
                    credits.append(f"- {x['title']} — {lic}, from {x['source']}")
                svg, title, colour = (src / f"simple-icons/icons/{w}.svg").read_text(), x["title"], x["hex"]
            cells.append(raster(svg))
            rows.append(f"{w}|{title}|{colour}")
    n = -(-len(cells) // COLS)
    sheet = Image.new("RGBA", (COLS * CELL, n * CELL), (255, 255, 255, 0))
    for i, c in enumerate(cells):
        if c.mode == "L":
            white = Image.new("L", c.size, 255)
            c = Image.merge("RGBA", (white, white, white, c))
        sheet.paste(c, (i % COLS * CELL, i // COLS * CELL))
    sheet.save(ROOT / "assets/icons.png", optimize=True)
    (ROOT / "src/icons.txt").write_text("\n".join(rows) + "\n")
    (ROOT / "assets/icons-credits.md").write_text(
        "# Tab icons\n\nThe marks belong to their owners and only name the system a tab is connected to; their presence\n"
        "implies no endorsement. Drawings: [Simple Icons](https://simpleicons.org) (CC0 1.0),\n"
        "[Devicon](https://devicon.dev) (MIT, Copyright (c) 2015 konpa), [Lucide](https://lucide.dev) (ISC, Copyright (c)\n"
        "Lucide Icons and Contributors), reduced to one colour, and [Dashboard Icons](https://github.com/homarr-labs/dashboard-icons)\n"
        "(Apache-2.0, Copyright (c) 2024 Bjorn Lammers, Meier Lukas, Thomas Camlong and Homarr Labs). These have a licence of their own:\n\n"
        + "\n".join(sorted(credits)) + "\n")
    print(len(cells), "icons")


if __name__ == "__main__":
    main()
