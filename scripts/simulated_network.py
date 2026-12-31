"""A home with 44 devices in one container, some of them hostile, and Watchling in the middle of it.

Shows that nothing is sent before a person allowed it, that nothing ever leaves the network, that devices are asked
one question at a time, and that no answer of a stranger breaks anything. Start it with `simulated_network.sh`.
"""

import collections, json, os, re, selectors, socket, struct, subprocess, sys, threading, time

NET, ME = "192.168.77.", 5
LAN = {"239.255.255.250", "224.0.0.251", "224.0.0.22"}
APPLE, ESP, HP = "50:a6:d8", "24:0a:c4", "3c:d9:2b"


def mac(n, maker=None):
    return f"{maker}:00:00:{n:02x}" if maker else f"5e:00:00:00:00:{n:02x}"


# Name, number, maker of the hardware address.
ROUTER, CAMERA, PRINTER, NAS, LONG, ENDLESS, SLOW, ELSEWHERE, BOMB, IMPOSTOR, EVERY_DOOR, REDIS, FLOOD, SILENT = 1, 10, 11, 12, 20, 21, 22, 23, 24, 25, 26, 27, 28, 30
MACS = {ROUTER: mac(1, HP), ME: mac(ME, APPLE), CAMERA: mac(10, ESP), PRINTER: mac(11, HP), NAS: mac(12, HP)}
MACS |= {n: mac(n) for n in range(20, 29)} | {n: mac(n) for n in range(30, 60)}


def ip(*args, ns=None):
    subprocess.run(["ip", *(["-n", ns] if ns else []), *map(str, args)], check=True)


def inside(n):
    """This thread works in the network of device n from now on. What it opens stays there."""
    with open(f"/var/run/netns/d{n}") as f:
        os.setns(f.fileno(), os.CLONE_NEWNET)


def build():
    ip("link", "add", "br0", "type", "bridge")
    ip("link", "set", "br0", "up")
    for n, address in MACS.items():
        ip("netns", "add", f"d{n}")
        subprocess.run(["ip", "netns", "exec", f"d{n}", "sysctl", "-qw", "net.ipv6.conf.all.disable_ipv6=1", "net.ipv6.conf.default.disable_ipv6=1"], check=True)
        ip("link", "add", f"v{n}", "type", "veth", "peer", "name", "eth0", "address", address, "netns", f"d{n}")
        ip("link", "set", f"v{n}", "master", "br0", "up")
        ip("addr", "add", f"{NET}{n}/24", "dev", "eth0", ns=f"d{n}")
        ip("link", "set", "lo", "up", ns=f"d{n}")
        ip("link", "set", "eth0", "up", ns=f"d{n}")
        if n != ROUTER:
            ip("route", "add", "default", "via", f"{NET}{ROUTER}", ns=f"d{n}")
    # Some devices drop everything instead of saying that a door is closed. They still say who has the address (ARP).
    for n in range(SILENT, SILENT + 6):
        subprocess.run(["tc", "-n", f"d{n}", "qdisc", "add", "dev", "eth0", "clsact"], check=True)
        subprocess.run(["tc", "-n", f"d{n}", "filter", "add", "dev", "eth0", "ingress", "protocol", "ip", "matchall", "action", "drop"], check=True)


def page(body, status="200 OK", more=""):
    body = body.encode() if isinstance(body, str) else body
    return f"HTTP/1.1 {status}\r\nContent-Type: text/html\r\n{more}Content-Length: {len(body)}\r\n\r\n".encode() + body


def described(name, kind="urn:schemas-upnp-org:device:InternetGatewayDevice:1"):
    return page(f"""<?xml version="1.0"?><root xmlns="urn:schemas-upnp-org:device-1-0"><device><deviceType>{kind}</deviceType><friendlyName>{name}</friendlyName>
<serviceList><service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/ctl</controlURL></service></serviceList></device></root>""")


def mapping(outside, to, inside_, by):
    return page(f"""<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:R xmlns:u="x"><NewExternalPort>{outside}</NewExternalPort><NewProtocol>TCP</NewProtocol>
<NewInternalPort>{inside_}</NewInternalPort><NewInternalClient>{to}</NewInternalClient><NewPortMappingDescription>{by}</NewPortMappingDescription></u:R></s:Body></s:Envelope>""")


def web(n, conn, asked):
    index = re.search(rb"Index>(\d+)<", asked)
    index = int(index[1]) if index else 0
    if n == ROUTER:
        if b"/ctl" in asked:
            forwards = [(8554, f"{NET}{CAMERA}", 554, "Cam"), (3074, f"{NET}{SILENT}", 3074, "Game")]
            return conn.sendall(mapping(*forwards[index]) if index < 2 else page("none", "500 No"))
        return conn.sendall(described("Home router") if b"/root" in asked else page("<title>Router &amp; more</title>"))
    if n == CAMERA:
        return conn.sendall(page("<html><TITLE>IPCam <script>alert(1)</script></TITLE>"))
    if n == LONG:
        return conn.sendall(page("<title>" + "\u202e\x1b[31mA\u200b" * 10_000 + "</title>"))
    if n == ENDLESS:
        conn.sendall(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
        while True:
            conn.sendall(b"FFFF\r\n" + b"x" * 65535 + b"\r\n")
    if n == SLOW:
        for byte in b"HTTP/1.1 200 OK\r\n\r\n<title>Slow" * 99:
            conn.sendall(bytes([byte]))
            time.sleep(1)
    if n == ELSEWHERE:
        return conn.sendall(page("", "302 Found", "Location: http://8.8.8.8/\r\n"))
    if n == BOMB:
        return conn.sendall(page('<!DOCTYPE x [<!ENTITY a "aaaaaaaaaa">' + "".join(f'<!ENTITY {chr(98 + i)} "{("&" + chr(97 + i) + ";") * 10}">' for i in range(9)) + "]><root><friendlyName>&j;</friendlyName></root>"))
    if n == IMPOSTOR:
        # Says that it is the router, and has a new open door for each question.
        return conn.sendall(mapping(index + 1, f"{NET}{NAS}", 445, "Impostor") if b"/ctl" in asked else described("Impostor"))
    conn.sendall(os.urandom(5000))


def talk(n, port, conn):
    with conn:
        conn.settimeout(5)
        try:
            if port == 22:
                conn.sendall(b"SSH-2.0-OpenSSH_9.2 \xff\xfe\x07\r\n")
            if port in (80, 3000, 5000, 8000, 8080, 8123):
                web(n, conn, conn.recv(65535))
            else:
                conn.recv(100)
        except OSError:
            pass


def record(name, kind, data):
    return b"".join(bytes([len(x)]) + x for x in name) + b"\0" + struct.pack(">HHIH", kind, 1, 120, len(data)) + data


def label(name):
    return b"".join(bytes([len(x)]) + x for x in name) + b"\0"


def announcement(name, kind, host, address):
    service = [kind.encode(), b"_tcp", b"local"]
    full, host = [name.encode()[:63], *service], [host.encode(), b"local"]
    records = [
        record([b"_services", b"_dns-sd", b"_udp", b"local"], 12, label(service)),
        record(service, 12, label(full)),
        record(full, 33, struct.pack(">HHH", 0, 0, 80) + label(host)),
        record(full, 16, b"\0"),
        record(host, 1, socket.inet_aton(address)),
    ]
    return struct.pack(">HHHHHH", 0, 0x8400, 0, len(records), 0, 0) + b"".join(records)


ANNOUNCE = {
    PRINTER: [announcement("Printer in the office", "_ipp", "printer", f"{NET}{PRINTER}")],
    NAS: [announcement("Family photos", "_smb", "nas", f"{NET}{NAS}")],
    # Claims to be reachable outside of this network.
    ELSEWHERE: [announcement("Elsewhere", "_http", "elsewhere", "8.8.8.8"), os.urandom(400)],
    FLOOD: [announcement(f"Made up {n}", f"_x{n % 300}", f"h{n}", f"{NET}{FLOOD}") for n in range(2000)],
}
LOCATION = {
    ROUTER: [f"http://{NET}{ROUTER}:80/root.xml"],
    ELSEWHERE: ["http://8.8.8.8/root.xml", f"http://{NET}{ROUTER}/ctl", "http://10.9.9.9:80/", "file:///etc/passwd"],
    BOMB: [f"http://{NET}{BOMB}/{n}.xml" for n in range(500)],
    SLOW: [f"http://{NET}{SLOW}/{n}.xml" for n in range(500)],
    IMPOSTOR: [f"http://{NET}{IMPOSTOR}/root.xml"],
}


def devices():
    """All of them in one thread that waits, and one for each conversation."""
    doors = {ROUTER: [80, 443], CAMERA: [23, 80, 554], PRINTER: [80, 631, 9100], NAS: [22, 445, 8080], LONG: [80], ENDLESS: [80, 8080], SLOW: [80, 8000], ELSEWHERE: [80], BOMB: [80], IMPOSTOR: [80], REDIS: [2375, 5555, 6379]}
    source = open("/engine/crates/network/src/doors.rs").read()
    doors[EVERY_DOOR] = [int(port) for port in re.search(r"PORTS: \[u16; \d+\] = \[(.*?)\]", source, re.S)[1].replace("\n", "").split(",") if port.strip()]
    wait = selectors.DefaultSelector()
    speakers = {}
    for n, ports in doors.items():
        inside(n)
        for port in ports:
            s = socket.create_server((f"{NET}{n}", port), backlog=50)
            wait.register(s, selectors.EVENT_READ, (n, port))
    for n in LOCATION:
        inside(n)
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.bind(("", 1900))
        s.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, socket.inet_aton("239.255.255.250") + socket.inet_aton(f"{NET}{n}"))
        wait.register(s, selectors.EVENT_READ, (n, "ssdp"))
    for n in ANNOUNCE:
        inside(n)
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.bind((f"{NET}{n}", 5353))
        speakers[n] = s

    def announce():
        while True:
            for n, s in speakers.items():
                for packet in ANNOUNCE[n]:
                    s.sendto(packet, ("224.0.0.251", 5353))
            time.sleep(1.5)

    threading.Thread(target=announce, daemon=True).start()
    while True:
        for key, _ in wait.select():
            n, port = key.data
            if port == "ssdp":
                _, asker = key.fileobj.recvfrom(2048)
                for url in LOCATION[n]:
                    key.fileobj.sendto(f"HTTP/1.1 200 OK\r\nLOCATION: {url}\r\nST: x\r\n\r\n".encode(), asker)
            else:
                threading.Thread(target=talk, args=(n, port, key.fileobj.accept()[0]), daemon=True).start()


class Wire:
    """Everything that leaves Watchling's computer, seen from outside of it."""

    def __init__(self):
        inside(ME)
        self.s = socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(3))
        self.s.setsockopt(socket.SOL_SOCKET, 35, 1)  # SO_TIMESTAMPNS: when the packet passed, however busy we are.
        self.s.bind(("eth0", 0))
        self.s.setsockopt(socket.SOL_SOCKET, 33, 64 << 20)  # SO_RCVBUFFORCE: more than the usual limit
        self.asked, self.kinds, self.sent, self.to, self.open, self.most, self.syns = 0, collections.Counter(), 0, collections.Counter(), collections.defaultdict(dict), collections.Counter(), []
        threading.Thread(target=self.listen, daemon=True).start()

    def listen(self):
        own = bytes.fromhex(MACS[ME].replace(":", ""))
        while True:
            frame, more, _, _ = self.s.recvmsg(65535, 64)
            seconds, nano = struct.unpack("qq", more[0][2])
            now = seconds + nano / 1e9
            out, kind = frame[6:12] == own, frame[12:14]
            if out:
                self.sent += 1
            # A question is what Watchling starts: a new connection, or a packet without one. The rest is the system's
            # own work, such as saying goodbye, or asking again who has an address.
            if out:
                syn = kind == b"\x08\x00" and frame[23] == 6 and frame[47] & 2
                self.asked += bool(syn or (kind == b"\x08\x00" and frame[23] == 17))
                self.kinds["arp" if kind == b"\x08\x06" else "connect" if syn else f"protocol {frame[23]}"] += 1
            if kind == b"\x08\x06" and out:
                self.to["arp " + socket.inet_ntoa(frame[38:42])] += 1
            if kind != b"\x08\x00":
                continue
            start = 14 + (frame[14] & 15) * 4
            source, to = socket.inet_ntoa(frame[26:30]), socket.inet_ntoa(frame[30:34])
            if out:
                self.to[to] += 1
            if frame[23] == 6 and len(frame) > start + 13:
                a, b = struct.unpack(">HH", frame[start : start + 4])
                flags = frame[start + 13]
                other, own_port = (to, a) if out else (source, b)
                talks = self.open[other]
                if out and flags & 2:
                    # Watchling waits 0.6 seconds for an answer. Giving up sends nothing, so we have to know that.
                    for port in [port for port, (since, answered) in talks.items() if not answered and now - since > 0.55]:
                        del talks[port]
                    talks[own_port] = (now, False)
                    self.syns.append((now, other, b))
                    self.most[other] = max(self.most[other], len(talks))
                elif flags & 5:
                    talks.pop(own_port, None)
                elif own_port in talks:
                    talks[own_port] = (now, True)

    def lost(self):
        """How many packets we missed. The numbers only mean something if there are none."""
        return struct.unpack("II", self.s.getsockopt(263, 6, 8))[1]


def watchling(*args):
    done = subprocess.run(["ip", "netns", "exec", f"d{ME}", "/watchling", *args], capture_output=True, text=True, env={"WATCHLING_HOME": "/tmp/home"}, timeout=20)
    return done.returncode, done.stdout + done.stderr


failed = 0


def check(name, ok, more=""):
    global failed
    failed += not ok
    print("ok    " if ok else "WRONG ", name, more, flush=True)


def wait_for(what, seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if what():
            return True
        time.sleep(0.3)
    return False


def main():
    began = time.monotonic()
    build()
    threading.Thread(target=devices, daemon=True).start()
    wire = Wire()  # This thread is on Watchling's computer from now on.
    time.sleep(1)
    print(f"{len(MACS)} computers and devices after {time.monotonic() - began:.0f} s", flush=True)
    with open("/tmp/serve.log", "w") as log:
        service = subprocess.Popen(["/watchling", "serve"], env={"WATCHLING_HOME": "/tmp/home"}, stdout=log, stderr=log)
    status = lambda: watchling("status")[1].strip()

    # The computer has met its router, as every computer has.
    subprocess.run(["ip", "neigh", "replace", f"{NET}{ROUTER}", "lladdr", MACS[ROUTER], "dev", "eth0", "nud", "reachable"], check=True)
    wire.sent = 0
    time.sleep(5)
    check("asks first", "needs your answer" in status(), status())
    check("nothing is sent before the answer", wire.sent == 0, f"{wire.sent} {dict(wire.to)}")
    check("refuses to look without a yes", watchling("look")[0] == 2)

    start = time.monotonic()
    watchling("allow")
    done = lambda: json.load(open("/tmp/home/list.json"))["networks"] and all(place["ended"] for place in json.load(open("/tmp/home/list.json"))["networks"].values())
    check("one look comes to its end", wait_for(done, 100), f"{time.monotonic() - start:.0f} s")
    text = watchling("devices")[1]
    cards = {card["details"].split(" ")[0]: card for card in json.loads(watchling("devices", "--json")[1])}
    of = lambda n: cards.get(f"{NET}{n}", {"title": "", "about": "", "lines": []})
    ports = lambda n: sorted(int(line["details"].split()[1]) for line in of(n)["lines"])
    missing = [n for n in MACS if f"{NET}{n}" not in cards]
    check("finds every device, also the silent ones", not missing, f"{len(cards)}, missing {missing}")
    check("the printer", of(PRINTER)["title"] == "Printer in the office" and of(PRINTER)["about"].startswith("Printer") and ports(PRINTER) == [80, 631, 9100], str(of(PRINTER))[:200])
    check("the storage", of(NAS)["title"] == "Family photos" and ports(NAS) == [22, 445, 8080], of(NAS)["title"])
    check("the camera, and its bad doors on top", of(CAMERA)["about"].startswith("Camera") and [line["level"] for line in of(CAMERA)["lines"]] == ["look", "look", "fine"], str([line["text"][:40] for line in of(CAMERA)["lines"]]))
    check("the router", of(ROUTER)["title"] == "Home router" and of(ROUTER)["about"].startswith("Router"), of(ROUTER)["title"])
    check("this computer", of(ME)["title"] == "This computer" and of(ME)["known"])
    check("risky doors", [line["level"] for line in of(REDIS)["lines"]] == ["look"] * 3, ports(REDIS))
    check("a device with every door open", len(ports(EVERY_DOOR)) == 34, len(ports(EVERY_DOOR)))
    longest = max(len(card["title"]) for card in cards.values())
    check("names are short and harmless", longest <= 80 and not re.search("[\u202a-\u202e\u2066-\u2069\u200b\x00-\x09\x0b-\x1f]", text), f"longest {longest}, {of(LONG)['title'][:30]!r}")
    doors = watchling("doors")[1]
    check("what the router lets in, and only what the router says", "8554" in doors and "3074" in doors and "Impostor" not in doors, doors.split("This computer")[0].replace("\n", " "))

    outside = [to for to in wire.to if not to.replace("arp ", "").startswith(NET) and to not in LAN]
    check("nothing leaves the network", not outside, f"{sum(wire.to.values())} packets, outside: {outside}")
    lost = wire.lost()
    check("we saw every packet", lost == 0, f"{lost} missed")
    others = {to: most for to, most in wire.most.items() if most > 1}
    check("one question at a time for each device", not others, others)
    gaps = [b - a for n in MACS for a, b in zip(*(lambda t: (t, t[1:]))([when for when, to, _ in wire.syns if to == f"{NET}{n}"]))]
    print(f"       shortest time between two questions to the same device: {min(gaps) * 1000:.0f} ms", flush=True)
    check("a rest between two questions", min(gaps) > 0.018)
    peak = re.search(r"VmHWM:\s+(\d+)", open(f"/proc/{service.pid}/status").read())
    check("little memory", int(peak[1]) < 60_000, f"{int(peak[1]) // 1024} MB at most")

    # No after all, in the middle of a look.
    watchling("look")
    time.sleep(2)
    before = wire.asked
    watchling("allow", "no")
    time.sleep(1)
    quiet, kinds = wire.asked, wire.kinds.copy()
    time.sleep(6)
    check("a no stops it within a second", before > 0 and wire.asked == quiet, f"{wire.asked - quiet} questions later than that, and from the system: {dict(wire.kinds - kinds)}")

    # The same addresses with another router: a café.
    watchling("allow")
    time.sleep(1)
    subprocess.run(["ip", "neigh", "replace", f"{NET}{ROUTER}", "lladdr", "3c:d9:2b:99:99:99", "dev", "eth0", "nud", "permanent"], check=True)
    check("asks again in another network", wait_for(lambda: "needs your answer" in status(), 30), status())
    quiet = wire.sent
    time.sleep(5)
    check("and is quiet there", wire.sent == quiet, f"{wire.sent - quiet} packets")
    check("still running, without a complaint", service.poll() is None and not open("/tmp/serve.log").read(), open("/tmp/serve.log").read()[:300])
    watchling("stop")
    check("stops when asked", wait_for(lambda: service.poll() is not None, 5) and service.returncode == 0 and watchling("status")[0] == 3)
    if "--show" in sys.argv:
        print(text, doors)
    print(f"{failed} wrong, {time.monotonic() - began:.0f} s", flush=True)
    os._exit(min(failed, 1))


main()
