#!/usr/bin/env python3
"""Private installed Chromium, exercised through authenticated seat MCP.

Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
Adapted from the private admission fixture in crates/bboxy450-term/tests/dream_read.rs.
"""
import base64
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import shlex
import signal
import struct
import subprocess
import sys
import tempfile
import time
from urllib.parse import quote


def until(probe, description, seconds=8):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if found := probe():
            return found
        time.sleep(0.025)
    raise AssertionError(description)


TOOLS = {"browser_open", "browser_pane", "browser_cdp", "browser_screenshot", "browser_close"}
ADMISSION = ("BBOXY_SOCK", "BBOXY_SEAT_ID", "BBOXY_GENERATION", "BBOXY_CAPABILITY_FILE")
INIT = {
    "protocolVersion": "2025-11-25",
    "capabilities": {},
    "clientInfo": {"name": "private-browser-fixture", "version": "1"},
}


class PrivateApp:
    def __init__(self, bundle, root):
        self.bundle = bundle
        self.bin = bundle / "Contents/MacOS/bboxy450-singularity"
        self.root = root
        self.run = root / "run"
        self.work = root / "repository"
        self.home = root / "home"
        self.env = {
            "HOME": str(self.home), "ZDOTDIR": str(self.home),
            "PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "TERM": "xterm-256color",
            "LANG": "en_US.UTF-8", "BBOXY_TEST_CEF": "1",
        }
        for path in (self.work / ".bboxy", self.home):
            path.mkdir(parents=True, mode=0o700)
        # Capture only paths to this fixture seat's own admission. The real
        # installed bridge reads its capability file directly.
        probe = (
            "import json,os,pathlib;"
            "seat=os.environ['BBOXY_SEAT_ID'];"
            f"path=pathlib.Path({str(root)!r}, seat+'.admission');"
            "temp=path.with_suffix('.tmp');"
            f"temp.write_text(json.dumps({{k:os.environ[k] for k in {ADMISSION!r}}}));"
            "temp.replace(path)"
        )
        (self.home / ".zshrc").write_text(
            f"/usr/bin/python3 -c {shlex.quote(probe)}\nexec /bin/cat\n"
        )
        subprocess.run(["/usr/bin/git", "init", "-q", self.work],
                       env=self.env, timeout=10, check=True)
        self.log = root / "app.log"
        self.launch_window()

    def launch_window(self, capture=None):
        args = [self.bin, "--headless", "--ctl", "--unattended", "--test-account",
                self.root / "account", "--run-dir", self.run, "--repository", self.work]
        if capture:
            args += ["--capture", capture]
        with self.log.open("a") as log:
            self.app = subprocess.Popen(
                args, env=self.env, stdin=subprocess.DEVNULL, stdout=log,
                stderr=log, start_new_session=True,
            )

    def ctl(self, *args, optional=False):
        out = subprocess.run([self.bin, "ctl", "--run-dir", self.run, *args],
                             env=self.env, capture_output=True, text=True, timeout=12)
        if out.returncode and optional:
            return None
        assert out.returncode == 0, (args, out.stdout[-2000:], out.stderr[-2000:])
        return json.loads(out.stdout)["data"]

    def ready(self):
        def ready():
            assert self.app.poll() is None, "private headless app exited early"
            status = self.ctl("app", "status", optional=True)
            if status and status["backend_ready"] and status["gui_ready"]:
                return status
            return None

        status = until(ready, "headless private app did not start", 40)
        assert status["windows"] == 0 and status["custody_backend"] == "file", status

    def start(self):
        self.ready()
        self.swarm = self.ctl("ui", "layout")["swarm"]
        self.ctl("ui", "swarm-workdir", self.swarm, self.work)

    def reattach(self, capture):
        self.app.send_signal(signal.SIGHUP)
        assert self.app.wait(timeout=15) == 0, "private window failed to detach"
        self.launch_window(capture)
        self.ready()

    def seat(self, name, role):
        seat = self.ctl("seat", "spawn", "zsh", "--place", "tab", "--name", name,
                        "--swarm", self.swarm, "--cwd", self.work, "--role", role)["seat"]
        path = self.root / (seat + ".admission")
        until(path.exists, "private seat admission did not arrive")
        admission = json.loads(path.read_text())
        assert admission["BBOXY_SEAT_ID"] == seat
        return seat, self.env | admission

    def mcp(self, environment, method, params=None):
        frames = [
            {"id": 1, "method": "initialize", "params": INIT},
            {"method": "notifications/initialized"},
            {"id": 2, "method": method, "params": params or {}},
        ]
        wire = "".join(json.dumps({"jsonrpc": "2.0", **frame}) + "\n" for frame in frames)
        result = subprocess.run([self.bin, "mcp"], env=environment, input=wire,
                                capture_output=True, text=True, timeout=13, check=True)
        replies = {frame["id"]: frame for line in result.stdout.splitlines()
                   if "id" in (frame := json.loads(line))}
        assert "result" in replies[1] and "result" in replies[2], replies
        return replies[2]["result"]

    def tool(self, seat, name, error=None, **arguments):
        response = self.mcp(seat, "tools/call", {"name": name, "arguments": arguments})
        data = response["structuredContent"]
        if error:
            assert response["isError"] and data["error"]["code"] == error, (name, data)
        else:
            assert not response["isError"], (name, data)
        return data

    def evaluate(self, seat, expression, allow_busy=False, **arguments):
        response = self.mcp(seat, "tools/call", {
            "name": "browser_cdp",
            "arguments": {"method": "Runtime.evaluate",
                          "params": {"expression": expression, "returnByValue": True},
                          **arguments},
        })
        result = response["structuredContent"]
        if allow_busy and response["isError"] and result["error"]["code"] == "browser_busy":
            return None
        assert not response["isError"], result
        return result["result"]["result"]["value"]

    def screenshot(self, seat, full_page=False):
        def capture():
            response = self.mcp(seat, "tools/call", {
                "name": "browser_screenshot",
                "arguments": {"full_page": full_page},
            })
            data = response["structuredContent"]
            if response["isError"] and data["error"]["code"] == "provider_busy":
                return None
            assert not response["isError"], data
            return data

        artifact = until(capture, "screenshot publisher did not become available")
        return self.png(seat, artifact)

    def png(self, seat, artifact):
        assert artifact["media_type"] == "image/png" and artifact["revision"] == 1, artifact
        link = self.tool(seat, "artifact_read", id=artifact["id"])["resource"]["uri"]
        image = bytearray()
        while link:
            result = self.mcp(seat, "resources/read", {"uri": link})
            part, = result["contents"]
            assert part["mimeType"] == "image/png" and part["_meta"]["bboxy450/offset"] == len(image)
            image += base64.b64decode(part["blob"], validate=True)
            link = part["_meta"].get("bboxy450/next")
        assert len(image) == artifact["bytes"] and image[:8] == b"\x89PNG\r\n\x1a\n"
        return image

    def rows(self):
        processes = subprocess.check_output(["/bin/ps", "-axww", "-o", "pid=,pgid=,command="],
                                           text=True, timeout=3)
        owned = []
        for line in processes.splitlines():
            pid, pgid, argv = line.split(maxsplit=2)
            if argv.startswith(str(self.bundle) + "/Contents/"):
                owned.append((int(pid), int(pgid), argv))
        return owned

    def browsers(self):
        return [(pid, pgid, argv) for pid, pgid, argv in self.rows()
                if " browser-host " in argv or "/Contents/Frameworks/" in argv]

    def host(self, seat):
        pid, pgid, argv = until(
            lambda: next((row for row in self.browsers() if f"/browsers/{self.swarm}" in row[2]), None),
            "owned browser host not observed",
        )
        assert pid == pgid
        return pid, Path(argv.split(" browser-host ", 1)[1])

    def stop(self):
        self.ctl("app", "stop", optional=True)
        self.app.wait(timeout=12)
        until(lambda: not self.browsers(), "backend stop left browser processes")
        assert not list(self.run.glob("browser-*")), "backend stop left a browser profile"

    def cleanup(self):
        if self.app.poll() is None:
            try:
                self.ctl("app", "stop", optional=True)
            except subprocess.TimeoutExpired:
                pass
        # The install path is a newly created fixture directory. Only exact
        # processes observed executing binaries from this private bundle qualify.
        for pid, _, _ in self.rows():
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        self.app.wait(timeout=10)


def page(title):
    return "data:text/html," + quote(
        f"<title>{title}</title><style>html{{background:#1b5cb5}}"
        "body{margin:0;min-height:1440px}</style>", safe=""
    )


def read_png(png, x=None, y=None):
    bmp = png.with_suffix(".bmp")
    bmp.unlink(missing_ok=True)
    subprocess.run(["/usr/bin/sips", "-s", "format", "bmp", png, "--out", bmp],
                   capture_output=True, timeout=5, check=True)
    image = bmp.read_bytes()
    assert image[:2] == b"BM"
    offset, = struct.unpack_from("<I", image, 10)
    width, rows, planes, bits, compression = struct.unpack_from("<iiHHI", image, 18)
    height = abs(rows)
    assert planes == 1 and bits in (24, 32) and compression in (0, 3)
    stride = ((width * bits + 31) // 32) * 4
    x = width // 2 if x is None else x
    y = height // 2 if y is None else y
    assert 0 <= x < width and 0 <= y < height, (x, y, width, height)
    base = offset + stride * (height - y - 1 if rows > 0 else y) + x * (bits // 8)
    return (width, height), tuple(reversed(image[base:base + 3]))


def sample_png(app, data, height):
    png = app.root / "mcp.png"
    png.write_bytes(data)
    assert read_png(png) == ((1024, height), (27, 92, 181))


def pane_page(title):
    return "data:text/html," + quote(f"""<title>{title}</title>
        <style>
            html, body {{margin:0; height:100%; background:#1b5cb5}}
            body {{min-height:1200px}}
            body.changed {{background:#c3492a}}
            button {{width:100%; height:100%; color:transparent; background:transparent;
                     border:0; outline:none}}
            input {{position:absolute; top:10px; left:10px}}
        </style>
        <body><button aria-label="Change color" onclick="
            document.body.classList.add('changed');
            document.title='Clicked in pane';
        ">Change color</button><input id="entry" aria-label="Browser input" spellcheck="false"></body>""", safe="")


def pane_frame(app, pane):
    def produced():
        layout = app.ctl("ui", "layout")
        rect = layout.get("regions", {}).get(f"browser/{pane}/frame")
        return rect if layout["focused"] == pane else None
    return until(produced, f"browser pane {pane} did not present a frame", 20)


def pane_pixel(app, png, point):
    receipt = app.ctl("seat", "capture", "window", png)
    assert receipt["offscreen"] and receipt["frame_seq"] > 0 and not receipt["stale"], receipt
    return read_png(png, *point)[1]


def verify_pane(app, first_id, first, pid, expected_pane):
    focused = app.ctl("ui", "layout")["focused"]
    opened = app.tool(first, "browser_pane", url=pane_page("Shared browser"), split="right")
    pane = opened["pane"]
    assert opened["seat"] == first_id and pane == expected_pane != first_id
    assert app.ctl("ui", "layout")["focused"] == focused
    # The first browser_open already chose a background tab. Only the window can reveal it.
    assert app.evaluate(first, "document.title", pane=pane) == "Shared browser"
    app.ctl("ui", "focus", first_id)
    app.ctl("ui", "open", "browser", pane_page("Shared browser"))
    assert app.host(first_id)[0] == pid, "presenting the page started another browser"
    pane_frame(app, pane)
    before = app.root / "window-before.png"
    app.reattach(before)
    x, y, w, h = pane_frame(app, pane)
    point = (round(x + w * .55), round(y + h * .52))
    until(lambda: before.is_file() and before.read_bytes().endswith(b"IEND\xaeB`\x82"),
          "headless --capture did not finish writing the retained browser pane")
    initial = read_png(before, *point)
    assert initial[1] == (27, 92, 181), (initial, point, (x, y, w, h))
    assert app.host(first_id)[0] == pid
    assert app.evaluate(first, "document.title", pane=pane) == "Shared browser"

    app.ctl("ui", "click", *map(str, point))
    until(lambda: app.evaluate(first, "[document.title, document.body.className]", pane=pane)
          == ["Clicked in pane", "changed"],
          "scripted window click did not change the pane's Chromium DOM")
    after = app.root / "window-after.png"
    until(lambda: pane_pixel(app, after, point) == (195, 73, 42),
          "next window capture did not show the click's new Chromium pixels")
    app.ctl("ui", "input", json.dumps([
        {"kind": "click", "x": round(x + 25), "y": round(y + 18)},
        {"kind": "key", "logical": "a", "physical": "KeyA", "unmodified": "a",
         "event": "press", "text": "a"},
        {"kind": "key", "logical": "a", "physical": "KeyA", "unmodified": "a",
         "event": "release", "text": "a"},
        {"kind": "commit", "text": "β"},
        {"kind": "wheel", "x": point[0], "y": point[1], "dy": -200},
    ]))
    value = "document.querySelector('#entry').value"
    try:
        until(lambda: app.evaluate(first, value) == "aβ",
              "native key or IME text did not reach Chromium")
    except AssertionError as error:
        received = app.evaluate(first, f"JSON.stringify([{value}, document.activeElement.id])")
        raise AssertionError(f"{error}: {received}") from error
    until(lambda: app.evaluate(first, "scrollY > 0"), "native wheel did not scroll Chromium")
    print("retained pane capture RGB (27, 92, 181) → (195, 73, 42) after native click,"
          " with the changed title and class read through the same pane's CDP")
    return pane, point


def verify_login(app, seat):
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    from threading import Thread

    class Site(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b"<title>Login fixture</title>")

    with ThreadingHTTPServer(("127.0.0.1", 0), Site) as site:
        Thread(target=site.serve_forever, daemon=True).start()
        try:
            url = f"http://127.0.0.1:{site.server_port}/"
            app.tool(seat, "browser_open", url=url)
            app.evaluate(seat, "document.cookie='login=yes'; localStorage.user='boxy'; true")
            peer_id, peer = app.seat("Login peer", "executor")
            app.tool(peer, "browser_open", url=url)
            assert app.evaluate(peer, "document.cookie + ':' + localStorage.user") == "login=yes:boxy"
            assert app.tool(peer, "browser_close")["closed"]
            app.ctl("seat", "close", peer_id)
            assert app.tool(seat, "browser_close")["closed"]
            app.tool(seat, "browser_open", url=url)
            assert app.evaluate(seat, "document.cookie + ':' + localStorage.user") == "login=yes:boxy"
        finally:
            site.shutdown()


def pending(app, pool, seat, expected_error):
    def request(expression, timeout_ms, await_promise=False):
        response = app.mcp(seat, "tools/call", {
            "name": "browser_cdp",
            "arguments": {
                "method": "Runtime.evaluate",
                "params": {"expression": expression, "awaitPromise": await_promise},
                "timeout_ms": timeout_ms,
            },
        })
        data = response["structuredContent"]
        return data["error"]["code"] if response["isError"] else None, data

    def hold():
        def acquire():
            error, data = request("new Promise(() => {})", 8000, True)
            # The probe can reach the backend first and briefly own the slot.
            if error == "browser_busy":
                return None
            assert error == expected_error, data
            return True

        until(acquire, "fixture request kept losing admission to its probe", 6)

    held = pool.submit(hold)

    def admitted():
        assert not held.done(), ("fixture request finished before the admission probe", held.result())
        return request("1", 100)[0] == "browser_busy"

    until(admitted, "fixture request did not reach the per-seat flight slot", 6)
    return held


def verify(app):
    app.start()
    first_id, first = app.seat("First browser", "executor")
    second_id, second = app.seat("Second browser", "oracle")
    listed = {tool["name"] for tool in app.mcp(first, "tools/list")["tools"]}
    assert TOOLS <= listed
    assert app.tool(first, "orient")["actor"]["role"]["class"] == "worker"
    assert app.tool(second, "orient")["actor"]["role"]["class"] == "oracle"
    assert not app.browsers(), "browser started before browser_open"
    app.tool(second, "browser_cdp", "browser_absent", method="Runtime.evaluate")

    app.ctl("ui", "focus", second_id)
    data = app.tool(first, "browser_open", url=page("Chromium A"))
    assert data["pane"] != first_id and data["seat"] == first_id
    app.tool(first, "browser_cdp", method="Page.bringToFront")
    assert app.evaluate(first, "document.hasFocus() && !document.hidden")
    assert app.ctl("ui", "layout")["focused"] == second_id
    assert data["title"] == "Chromium A" and data["url"].startswith("data:text/html,")
    assert data["http_status"] is None
    first_pid, first_profile = app.host(first_id)
    assert app.evaluate(first, "document.title") == "Chromium A"
    assert app.evaluate(first, "(globalThis.boxyPrivate = 42)") == 42

    app.tool(second, "browser_open", url=page("Chromium B"))
    second_pid, _ = app.host(second_id)
    assert first_pid == second_pid
    assert app.evaluate(second, "document.title + ':' + typeof boxyPrivate") == "Chromium B:undefined"
    assert app.evaluate(first, "document.title") == "Chromium A"
    until(lambda: any("Helper (Renderer)" in row[2] for row in app.browsers()),
          "bundled renderer helper was never observed")

    big = app.tool(first, "browser_cdp", method="Runtime.evaluate",
                   params={"expression": "'x'.repeat(550000)", "returnByValue": True})
    assert big["result"] is None and big["cut"], big.keys()

    sample_png(app, app.screenshot(first), 768)
    sample_png(app, app.screenshot(first, full_page=True), 1440)

    app.tool(first, "browser_cdp", "browser_timeout", method="Runtime.evaluate", timeout_ms=35,
             params={"expression": "new Promise(r => setTimeout(() => r('stale'), 250))",
                     "awaitPromise": True})
    later = app.tool(first, "browser_cdp", method="Runtime.evaluate",
                     params={"expression": "new Promise(r => setTimeout(() => r('current'), 550))",
                             "awaitPromise": True, "returnByValue": True})
    assert later["result"]["result"]["value"] == "current", later
    print("private MCP read two isolated pages and decoded viewport and full-page PNG pixels")
    pane, point = verify_pane(app, first_id, first, first_pid, data["pane"])
    app.tool(second, "browser_cdp", "browser_pane_unavailable", pane=pane, method="Runtime.evaluate")

    with ThreadPoolExecutor(max_workers=1) as pool:
        crashed = pending(app, pool, first, "browser_disconnected")
        os.kill(first_pid, signal.SIGKILL)
        crashed.result(timeout=6)
        assert first_profile.is_dir()
        def disconnected_pane():
            layout = app.ctl("ui", "layout")
            regions = layout.get("regions", {})
            return (layout["focused"] == pane and f"browser/{pane}/page" in regions
                    and f"browser/{pane}/frame" not in regions)
        until(disconnected_pane, "visible crash retained an old IOSurface")
        assert pane_pixel(app, app.root / "window-crash.png", point) != (195, 73, 42)
        app.tool(first, "browser_open", url=page("Chromium B"))
        pane_frame(app, pane)
        restarted, restarted_profile = app.host(first_id)
        assert restarted != first_pid and restarted_profile == first_profile
        assert app.evaluate(first, "document.title + ':' + typeof boxyPrivate") == "Chromium B:undefined"
        app.tool(second, "browser_open", url=page("Chromium B"))
        second_pid, _ = app.host(second_id)
        assert second_pid == restarted
        app.ctl("ui", "key", "cmd-w")
        assert restarted_profile.is_dir()
        until(lambda: f"browser/{pane}/page" not in app.ctl("ui", "layout").get("regions", {}),
              "native pane close left its pane visible")
        assert app.tool(first, "browser_close")["closed"] is False
        app.tool(first, "browser_open", url=page("Chromium A"))
        restarted, restarted_profile = app.host(first_id)
        assert app.evaluate(first, "document.title + ':' + typeof boxyPrivate") == "Chromium A:undefined"

        closing = pending(app, pool, first, "browser_closed")
        app.ctl("seat", "close", first_id)
        closing.result(timeout=5)
        assert restarted_profile.is_dir()
        assert app.evaluate(second, "document.title") == "Chromium B"
    app.ctl("ui", "focus", second_id)
    app.ctl("ui", "open", "browser", pane_page("Opened by the window"))
    until(lambda: app.evaluate(second, "document.title", allow_busy=True) == "Opened by the window",
          "window browser open did not use the focused seat's host")
    assert app.host(second_id)[0] == second_pid
    def window_pane():
        layout = app.ctl("ui", "layout")
        pane = layout.get("focused")
        return pane if f"browser/{pane}/frame" in layout.get("regions", {}) else None
    second_pane = until(window_pane, "window-opened pane did not paint")
    address = pane_page("Typed into the address field")
    app.ctl("ui", "input", json.dumps([
        {"kind": "key", "logical": "l", "physical": "KeyL", "unmodified": "l",
         "event": "press", "modifiers": {"command": True}},
        {"kind": "key", "logical": "l", "physical": "KeyL", "unmodified": "l",
         "event": "release", "modifiers": {"command": True}},
        {"kind": "commit", "text": address},
        {"kind": "key", "logical": "Enter", "physical": "Enter", "unmodified": "Enter",
         "event": "press"},
    ]))
    until(lambda: app.evaluate(second, "document.title", pane=second_pane) == "Typed into the address field",
          "address edit did not navigate the shared browser")
    assert app.tool(second, "browser_close", pane=second_pane)["closed"] is True
    until(lambda: not app.browsers(), "explicit/seat close left browser hosts or helpers")
    assert first_profile.is_dir()
    assert app.tool(second, "browser_close")["closed"] is False

    verify_login(app, second)
    # The backend owner must close an otherwise live browser too.
    app.tool(second, "browser_open", url=page("Backend shutdown"))
    app.host(second_id)
    app.stop()
    print("late reply fenced; killed host restarted; seat, tool and backend close reaped owned processes")


def main():
    bundle = Path(sys.argv[1]).resolve()
    assert bundle.parent.name.startswith("bboxy-browser-install."), "requires a private install"
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", bundle], check=True)
    for name in ("CEF-LICENSE.txt", "Chromium-CREDITS.html"):
        assert (bundle / "Contents/Resources" / name).stat().st_size > 1000
    assert (bundle / "Contents/Resources/browser-ATTRIBUTION.md").is_file()
    with tempfile.TemporaryDirectory(prefix="bboxy-browser-", dir="/tmp") as root:
        app = PrivateApp(bundle, Path(root).resolve())
        try:
            verify(app)
        except BaseException:
            print(app.log.read_text(errors="replace")[-6000:], file=sys.stderr)
            for log in sorted(app.run.glob("browser-*/*.log")):
                print(f"{log.name}\n{log.read_text(errors='replace')[-1800:]}", file=sys.stderr)
            raise
        finally:
            app.cleanup()


if __name__ == "__main__":
    main()
