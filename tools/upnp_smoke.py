#!/usr/bin/env python3
"""UPnP smoke test of a running sutge-renderer binary, acting like Audirvāna.

Starts the binary with a throwaway config on a spare port, then checks discovery,
descriptions, SOAP control and GENA events against docs/audirvana-spec.md.
It never plays audio and configures no mixer, so the DAC is not opened.

    tools/upnp_smoke.py target/release/sutge-renderer
"""
import http.server
import os
import re
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
import xml.etree.ElementTree as ET

PORT = 49299
AVT = "urn:schemas-upnp-org:service:AVTransport:1"
RCS = "urn:schemas-upnp-org:service:RenderingControl:1"
CMS = "urn:schemas-upnp-org:service:ConnectionManager:1"
failures = []


def check(cond, what):
    print(("ok   " if cond else "FAIL ") + what)
    if not cond:
        failures.append(what)


def lan_address():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.connect(("239.255.255.250", 1900))
    a = s.getsockname()[0]
    s.close()
    return a


def soap(base, service, action, args=(), instance=True):
    name = service.split(":")[-2]
    body_args = "<InstanceID>0</InstanceID>" if instance else ""
    for k, v in args:
        body_args += f"<{k}>{v}</{k}>"
    body = (
        '<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" '
        's:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body>'
        f'<u:{action} xmlns:u="{service}">{body_args}</u:{action}></s:Body></s:Envelope>'
    ).encode()
    req = urllib.request.Request(
        f"{base}/{name}/control",
        data=body,
        headers={"Content-Type": 'text/xml; charset="utf-8"', "SOAPACTION": f'"{service}#{action}"'},
    )
    try:
        with urllib.request.urlopen(req, timeout=5) as r:
            xml = r.read().decode()
            values = {e.tag: (e.text or "") for e in ET.fromstring(xml).iter() if "}" not in e.tag}
            return 200, values
    except urllib.error.HTTPError as e:
        xml = e.read().decode()
        code = re.search(r"<errorCode>(\d+)</errorCode>", xml)
        return e.code, {"errorCode": code.group(1) if code else None}


def gena(base, method, path, headers):
    host, port = base[len("http://"):].split(":")
    s = socket.create_connection((host, int(port)), timeout=5)
    req = f"{method} {path} HTTP/1.1\r\nHOST: {host}:{port}\r\n" + "".join(f"{k}: {v}\r\n" for k, v in headers.items()) + "\r\n"
    s.sendall(req.encode())
    data = b""
    while b"\r\n\r\n" not in data:
        chunk = s.recv(4096)
        if not chunk:
            break
        data += chunk
    s.close()
    head = data.decode(errors="replace").split("\r\n")
    status = int(head[0].split()[1])
    fields = {l.split(":", 1)[0].strip().upper(): l.split(":", 1)[1].strip() for l in head[1:] if ":" in l}
    return status, fields


class Events:
    def __init__(self, address):
        self.notifies = []
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_NOTIFY(self):
                body = self.rfile.read(int(self.headers.get("Content-Length", 0))).decode()
                outer.notifies.append((self.headers.get("SID"), int(self.headers.get("SEQ")), body))
                self.send_response(200)
                self.send_header("Content-Length", "0")
                self.end_headers()

            def log_message(self, *a):
                pass

        self.server = http.server.ThreadingHTTPServer((address, 0), Handler)
        self.url = f"http://{address}:{self.server.server_port}/"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def wait(self, n, timeout=5):
        until = time.time() + timeout
        while len(self.notifies) < n and time.time() < until:
            time.sleep(0.02)
        return len(self.notifies) >= n


def last_change_value(body, var):
    inner = re.search(r"<LastChange>(.*)</LastChange>", body, re.S).group(1)
    inner = inner.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", '"').replace("&amp;", "&")
    m = re.search(rf'<{var} val="([^"]*)"', inner)
    return m.group(1) if m else None


def main():
    binary = sys.argv[1] if len(sys.argv) > 1 else "target/release/sutge-renderer"
    address = lan_address()
    base = f"http://{address}:{PORT}"
    with tempfile.NamedTemporaryFile("w", suffix=".conf", delete=False) as conf:
        conf.write(f"name=sutge-renderer smoke test\ndevice=hw:CARD=Lite,DEV=0\nport={PORT}\nuuid=00000000-5375-7467-6500-736d6f6b6521\n")
    proc = subprocess.Popen([binary, "--config", conf.name], stderr=subprocess.PIPE, text=True)
    try:
        time.sleep(0.5)
        check(proc.poll() is None, "binary starts")

        # Discovery (A-DISC-1)
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.settimeout(2)
        s.sendto(
            b'M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: "ssdp:discover"\r\nMX: 1\r\n'
            b"ST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n",
            ("239.255.255.250", 1900),
        )
        found = None
        try:
            while True:
                data = s.recv(4096).decode()
                if "736d6f6b6521" in data:
                    found = data
                    break
        except socket.timeout:
            pass
        check(found is not None, "M-SEARCH MediaRenderer:1 is answered")
        if found:
            check(f"LOCATION: {base}/description.xml" in found, "LOCATION points at description.xml")
            check("ST: urn:schemas-upnp-org:device:MediaRenderer:1" in found, "ST echoes the search target")

        # Descriptions (A-DISC-2, A-DISC-3)
        desc = urllib.request.urlopen(f"{base}/description.xml", timeout=5).read().decode()
        ET.fromstring(desc)
        check("MediaRenderer:1" in desc and "sutge-renderer smoke test" in desc, "description.xml names the device")
        for name in ("AVTransport", "RenderingControl", "ConnectionManager"):
            scpd = urllib.request.urlopen(f"{base}/{name}/scpd.xml", timeout=5).read().decode()
            ET.fromstring(scpd)
            check("<actionList>" in scpd, f"{name} SCPD is valid XML")

        # Events (A-EVT-1)
        ev = Events(address)
        st, h = gena(base, "SUBSCRIBE", "/AVTransport/event", {"CALLBACK": f"<{ev.url}>", "NT": "upnp:event", "TIMEOUT": "Second-1801"})
        sid = h.get("SID", "")
        check(st == 200 and sid.startswith("uuid:") and h.get("TIMEOUT") == "Second-1801", "SUBSCRIBE AVTransport")
        check(ev.wait(1), "initial event arrives")
        if ev.notifies:
            check(ev.notifies[0][1] == 0, "initial event has SEQ 0")
            check(last_change_value(ev.notifies[0][2], "TransportState") == "NO_MEDIA_PRESENT", "initial state NO_MEDIA_PRESENT")
        st, h = gena(base, "SUBSCRIBE", "/AVTransport/event", {"SID": sid, "TIMEOUT": "Second-1801"})
        check(st == 200 and h.get("SID") == sid, "renewal keeps the SID")
        st, _ = gena(base, "SUBSCRIBE", "/AVTransport/event", {"SID": "uuid:unknown", "TIMEOUT": "Second-1801"})
        check(st == 412, "renewal of an unknown SID is 412")

        # Control (A-CTL-*)
        st, v = soap(base, AVT, "GetTransportInfo")
        check(st == 200 and v.get("CurrentTransportState") == "NO_MEDIA_PRESENT", "GetTransportInfo with no media")
        st, v = soap(base, AVT, "GetCurrentTransportActions")
        check(st == 200 and v.get("Actions"), "GetCurrentTransportActions is never empty")
        st, _ = soap(base, AVT, "Pause")
        check(st == 200, "Pause is accepted with no media")
        park = "http://192.0.2.1:21871/audirvana/z10/audioTest.pcm"
        st, _ = soap(base, AVT, "SetAVTransportURI", [("CurrentURI", park), ("CurrentURIMetaData", "")])
        check(st == 200, "SetAVTransportURI with the park URI")
        st, _ = soap(base, AVT, "Play", [("Speed", "1")])
        st2, v = soap(base, AVT, "GetTransportInfo")
        check(st == 200 and v.get("CurrentTransportState") == "STOPPED", "Play on the park URI does nothing")
        check(ev.wait(2), "SetAVTransportURI is evented")
        if len(ev.notifies) > 1:
            check(last_change_value(ev.notifies[-1][2], "AVTransportURI") == park, "event carries AVTransportURI")
            check(ev.notifies[-1][1] >= 1, "event SEQ increases")
        nxt = "http://192.0.2.1:21871/audirvana/z11/audio_f_2.wav"
        st, _ = soap(base, AVT, "SetNextAVTransportURI", [("NextURI", nxt), ("NextURIMetaData", "")])
        st2, v = soap(base, AVT, "GetMediaInfo")
        check(st == 200 and v.get("NextURI") == nxt and v.get("CurrentURI") == park, "SetNextAVTransportURI shows in GetMediaInfo")
        st, _ = soap(base, AVT, "SetNextAVTransportURI", [("NextURI", ""), ("NextURIMetaData", "")])
        st2, v = soap(base, AVT, "GetMediaInfo")
        check(st == 200 and v.get("NextURI") == "", "empty NextURI clears the next track")
        st, v = soap(base, AVT, "GetPositionInfo")
        check(st == 200 and v.get("RelTime") == "0:00:00.000" and v.get("TrackURI") == park, "GetPositionInfo")
        check(soap(base, AVT, "SetPlayMode", [("NewPlayMode", "NORMAL")])[0] == 200, "SetPlayMode NORMAL")
        check(soap(base, AVT, "SetPlayMode", [("NewPlayMode", "SHUFFLE")])[1].get("errorCode") == "712", "SetPlayMode SHUFFLE is 712")
        check(soap(base, AVT, "Previous")[1].get("errorCode") == "711", "Previous is 711")
        check(soap(base, AVT, "Seek", [("Unit", "REL_TIME"), ("Target", "-1:00:00")])[1].get("errorCode") == "711", "bad seek target is 711")
        check(soap(base, AVT, "Seek", [("Unit", "TRACK_NR"), ("Target", "1")])[1].get("errorCode") == "710", "unsupported seek unit is 710")
        st, v = soap(base, AVT, "Stop")
        check(st == 200, "Stop")
        st, v = soap(base, CMS, "GetProtocolInfo", instance=False)
        sink = v.get("Sink", "")
        check(st == 200 and "audio/wav" in sink and "audio/dff" in sink and "video" not in sink, "GetProtocolInfo: audio only, DFF included")
        check(soap(base, RCS, "GetVolume", [("Channel", "Master")])[1].get("errorCode") == "501", "GetVolume without a mixer is 501")
        check(soap(base, RCS, "ListPresets")[0] == 200, "ListPresets")
        # InstanceID other than 0
        name = AVT
        req_body = (
            '<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body>'
            f'<u:GetTransportInfo xmlns:u="{name}"><InstanceID>1</InstanceID></u:GetTransportInfo></s:Body></s:Envelope>'
        ).encode()
        try:
            urllib.request.urlopen(urllib.request.Request(f"{base}/AVTransport/control", data=req_body, headers={"SOAPACTION": f'"{AVT}#GetTransportInfo"'}), timeout=5)
            check(False, "InstanceID 1 is 718")
        except urllib.error.HTTPError as e:
            check("<errorCode>718</errorCode>" in e.read().decode(), "InstanceID 1 is 718")
        st, v = soap(base, AVT, "SetAVTransportURI", [("CurrentURI", ""), ("CurrentURIMetaData", "")])
        st2, v = soap(base, AVT, "GetTransportInfo")
        check(st == 200 and v.get("CurrentTransportState") == "NO_MEDIA_PRESENT", "empty URI resets to NO_MEDIA_PRESENT")

        st, _ = gena(base, "UNSUBSCRIBE", "/AVTransport/event", {"SID": sid})
        check(st == 200, "UNSUBSCRIBE")
        st, _ = gena(base, "UNSUBSCRIBE", "/AVTransport/event", {"SID": sid})
        check(st == 412, "second UNSUBSCRIBE is 412")
    finally:
        proc.send_signal(signal.SIGTERM)
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
        log = proc.stderr.read()
        os.unlink(conf.name)
    check(proc.returncode == 0, "SIGTERM stops it cleanly")
    print("--- renderer log ---\n" + log.strip())
    print(f"\n{'FAILED: ' + str(len(failures)) if failures else 'all checks passed'}")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
