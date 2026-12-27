# L'altro capo della prova: saluta, ripete ciò che riceve e lo annota.
import socket, sys
s = socket.create_server(("127.0.0.1", 2399))
log = open(sys.argv[1], "ab", buffering=0)
while True:
    c, _ = s.accept()
    c.sendall(b"Hello from the other side\r\n$ ")
    while d := c.recv(1024):
        log.write(d)
        c.sendall(d.replace(b"\r", b"\r\n$ "))
