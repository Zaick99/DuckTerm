#!/usr/bin/env python3
"""The icons a tab can wear: assets/icons.png (white on transparent, 64 px cells, 16 per row),
src/icons.txt (names and colours, same order) and assets/icons-credits.md.

    npm pack simple-icons devicon lucide-static      # unpack each into <dir>/<name>
    python tools/make_glyphs.py <dir>                # needs cairosvg and Pillow

Sources: Simple Icons (CC0), Devicon (MIT), Lucide (ISC). Marks whose own licence forbids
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
    "gamepad-2": "Giochi", "bot": "Bot",
}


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
    alpha = Image.new("L", (COLS * CELL, n * CELL), 0)
    for i, c in enumerate(cells):
        alpha.paste(c, (i % COLS * CELL, i // COLS * CELL))
    Image.merge("LA", (Image.new("L", alpha.size, 255), alpha)).save(ROOT / "assets/icons.png", optimize=True)
    (ROOT / "src/icons.txt").write_text("\n".join(rows) + "\n")
    (ROOT / "assets/icons-credits.md").write_text(
        "# Tab icons\n\nThe marks belong to their owners and only name the system a tab is connected to; their presence\n"
        "implies no endorsement. Drawings: [Simple Icons](https://simpleicons.org) (CC0 1.0),\n"
        "[Devicon](https://devicon.dev) (MIT, Copyright (c) 2015 konpa), [Lucide](https://lucide.dev) (ISC, Copyright (c)\n"
        "Lucide Icons and Contributors), reduced to one colour. These have a licence of their own:\n\n"
        + "\n".join(sorted(credits)) + "\n")
    print(len(cells), "icons")


if __name__ == "__main__":
    main()
