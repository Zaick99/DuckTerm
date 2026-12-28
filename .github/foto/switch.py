"""Ten simulated switches, one per port from 2301: only for the pictures of the README."""
import socketserver, sys

def show(n, c):
    i = int(n[-2:])
    if c.startswith("show mac address-table address"):
        out = "Vlan    Mac Address       Type        Ports\r\n----    -----------       --------    -----"
        return out + (f"\r\n  20    {c.split()[-1]}    DYNAMIC     Gi1/0/7" if i == 4 else "")
    if c.startswith("show interface"):
        return ("Port      Name        Status       Vlan  Speed\r\nGi1/0/1   uplink      connected    trunk 1000\r\n"
                "Gi1/0/2   ap-01       connected    20    1000\r\nGi1/0/3               notconnect   1     auto\r\n"
                "Gi1/0/4   printer     err-disabled 30    auto")
    if c.startswith("show ip"):
        return ("Interface    IP-Address      OK? Method Status   Protocol\r\nVlan1        unassigned      YES NVRAM  down     down\r\n"
                f"Vlan20       192.0.2.{10 + i}     YES NVRAM  up       up")
    if c.startswith("show log"):
        if i in (3, 8):
            return ("Dec 26 09:14:02 %LINK-3-UPDOWN: Interface Gi1/0/4, changed state to down\r\n"
                    "Dec 26 09:14:05 %PM-4-ERR_DISABLE: error detected on Gi1/0/4, putting in err-disable")
        return "Dec 26 08:00:00 %SYS-5-CONFIG_I: Configured from 192.0.2.5"
    if c.startswith("show ver"):
        return f"Cisco IOS Software, C2960X Software, Version 15.2(7)E8\r\n{n} uptime is 41 weeks, 2 days, 5 hours"
    return "% Invalid input detected at '^' marker." if c else ""

class Switch(socketserver.BaseRequestHandler):
    def handle(self):
        n = f"sw-{self.server.server_address[1] - 2300:02d}"
        put = lambda t: self.request.sendall(t.encode())
        self.request.sendall(b"\xff\xfb\x01\xff\xfb\x03")
        put(f"{n}#")
        for c in sys.argv[1:]:
            put(c + "\r\n" + show(n, c) + f"\r\n{n}#")
        line, skip = "", 0
        while data := self.request.recv(4096):
            for b in data:
                if skip: skip -= 1
                elif b == 255: skip = 2
                elif b == 13:
                    out = show(n, line.strip()); put("\r\n" + (out + "\r\n" if out else "") + f"{n}#"); line = ""
                elif b in (8, 127):
                    if line: line = line[:-1]; put("\b \b")
                elif b == 21: put("\b \b" * len(line)); line = ""
                elif 32 <= b < 127: line += chr(b); put(chr(b))

class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = daemon_threads = True

import threading
for p in range(2301, 2311):
    threading.Thread(target=Server(("0.0.0.0", p), Switch).serve_forever).start()
