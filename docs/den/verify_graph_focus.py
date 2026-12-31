# bboxy450 Singularity · Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Exercise the shared viewer without network access or generated site trees."""
import json
import os
import re
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread

try:
    from playwright.sync_api import sync_playwright
except ModuleNotFoundError:
    os.execvp("uv", ["uv", "run", "--offline", "--with", "playwright", "python", __file__])

root = Path(__file__).resolve().parents[2]
viewer = (root / "docs/den/public/den-view.js").read_text()
atlas = (root / "crates/bboxy450-den/atlas.html").read_text()
parts, routes = {}, {"/den-view.js": viewer, "/architecture/": atlas}
digest = "a" * 64
files = [[f"src/{i}.rs", digest, "Notes", ["api"], [f"test_{i}"]] for i in range(12)]
body = "\n".join(["Source https://github.com/bboxy450/example/blob/" + "b"*40 + "/src",
                  "Declared dependencies", json.dumps({
                      "sound": ["all dependencies", "cfg(unix) dev-dependencies"],
                      "generator": ["all build-dependencies"]}), "Coverage and limits", "[]", "",
                  "Rust source ledger [path,sha256,module notes,public names,test examples]",
                  *map(json.dumps, files)])


def record(key, name, deps, purpose, title=""):
    parts[key] = dict(title=title, name=name, summary=purpose, deps=deps, files=[], laws=[], models=[])
    links = "".join(f'  link "{dep}.den"\n' for dep in deps)
    heading = f'  title "{title}"\n' if title else ""
    intent = f'  intent "{purpose}"\n' if purpose else ""
    routes[f"/architecture/{key}.den"] = (
        f'recipe {name} {{\n{heading}{intent}{links}  constraint "Stay local"\n  body {json.dumps(body)}\n}}\n'
    )


keys = [f"Unit{i}" for i in range(49)]
record("Hub", "Internal", keys, "Combine inputs", "Sound mixer")
record("Parent", "Parent", ["Hub"], "Call mixer")
for i, key in enumerate(keys):
    record(key, key, [], f"Process input {i}" if i else "", "Voice input" if i == 48 else "")
routes["/architecture/map.json"] = json.dumps(dict(
    parts=parts, edges=[[k, d, "link"] for k, v in parts.items() for d in v["deps"]], prompt=""
))
routes["/offline/"] = atlas.replace('id="atlas">null', 'id="atlas">' + json.dumps(dict(
    title="Offline", parts={"Hub": dict(parts["Hub"], deps=[], body="Local only")},
    edges=[], prompt="", sources={"Hub.den": routes["/architecture/Hub.den"]}
)))
for name in ["vessel", "maker", "fit"]:
    routes[f"/{name}.den"] = (root / f"docs/den/public/{name}.den").read_text()
routes["/live/"] = '<a href="Singularity.den">Open</a><a href="/vessel.den">Manifest</a><a href="/42.den">Company</a><script src="/den-view.js"></script>'
routes["/live/Singularity.den"] = (root / "lab/live/Singularity.den").read_text()


routes["/42.den"] = """grimoire Internal {
  title "Keep a promise"
  intent "Track delivery"
  include den"promise"
  link "kb:client/terms"
  step Observe {
    gives "signal"
  }
  step Explain {
    feed Observe.signal
  }
}
"""


def check(page):
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.set_default_timeout(3000)
    page.goto(origin + "/architecture/#part/Hub")
    page.locator('#body a[href="Hub.den"]').click()
    view = page.locator("dialog")
    center = view.locator(".tile[aria-pressed=true]")
    assert center.locator("strong").inner_text() == "Sound mixer"
    assert "Combine inputs" in view.locator("#inspect").inner_text()
    assert ".den" not in view.locator(".viewer").inner_text() and not view.locator(".file").first.is_visible()
    links = view.locator(".outgoing button")
    assert links.count() == 49 and view.locator(".incoming button").count() == 1
    geometry = """field => {
        const center = field.querySelector('[aria-pressed=true]').getBoundingClientRect()
        const box = field.getBoundingClientRect()
        const tiles = [...field.querySelectorAll('.outgoing button')].map(b=>b.getBoundingClientRect())
        return Math.abs(center.x+center.width/2-box.x-box.width/2)<3 &&
          field.scrollWidth<=field.clientWidth+1 && tiles.every((t,i)=>!i || tiles[i-1].bottom<=t.top)
    }"""
    field = view.locator("#field")
    assert field.evaluate(geometry)
    # Broken controls for a displaced selection and colliding neighbors.
    for tile, shift in [(center, "translateX(15px)"), (links.nth(1), "translateY(-30px)")]:
        tile.evaluate("(el, shift) => el.style.transform = shift", shift)
        assert not field.evaluate(geometry)
        tile.evaluate("el => el.style.removeProperty('transform')")
    assert field.evaluate(geometry)
    assert "link →" in view.locator(".incoming").inner_text()
    assert "→ depends on" in links.first.inner_text()
    assert view.locator("svg path").count() >= 2
    assert "Voice input" in links.last.inner_text()
    for role, package in [("dependencies", "sound"), ("dev-dependencies", "sound"), ("build-dependencies", "generator")]:
        assert package in view.locator("#inspect details").filter(
            has=page.locator("summary", has_text=re.compile("^" + role + " ·"))).last.text_content()
    links.last.focus()
    assert "Process input 48" in view.locator("#inspect").inner_text()
    links.last.press("Enter")
    page.wait_for_selector("dialog h1:text-is('Voice input')")
    assert "Sound mixer" in view.locator(".incoming").inner_text()
    view.locator("#back").click()
    links.first.click()
    page.wait_for_selector("dialog h1:text-is('Unit0')")
    assert "Purpose unavailable" in view.locator(".viewer").inner_text()
    view.locator("#back").click()
    view.locator("summary", has_text="Pinned source").click()
    view.locator("input").fill("test_11")
    assert view.locator(".file:visible").count() == 1
    view.locator(".file:visible").click()
    assert digest in view.locator("#inspect").text_content()
    view.locator("#source").click()
    assert view.locator("#code").text_content() == routes["/architecture/Hub.den"]
    with page.expect_download() as download:
        view.locator("#save").click()
    assert download.value.path().read_text() == routes["/architecture/Hub.den"]
    page.keyboard.press("Escape")
    assert page.url.endswith("#part/Hub")
    page.goto(origin + "/live/")
    page.click("a")
    page.wait_for_selector("dialog .tile")
    assert view.locator(".tile").count() == 4
    page.keyboard.press("Escape")
    page.click("text=Manifest")
    view.locator(".outgoing button").first.focus()
    page.wait_for_function("""() => document.querySelector('dialog div').shadowRoot
        .querySelector('#inspect p').textContent !== 'Purpose unavailable'""")
    assert "servitor" in view.locator(".outgoing").inner_text()
    page.keyboard.press("Escape")
    page.click("text=Company")
    view.locator("h1", has_text="Keep a promise").wait_for()
    requests = []
    page.on("request", lambda r: requests.append(r.url))
    for ref in ["promise", "kb:client/terms"]:
        item = view.locator(".outgoing button", has_text=ref)
        item.focus()
        item.press("Enter")
        assert "Unresolved" in view.locator("#inspect").inner_text()
    assert not requests
    assert view.locator(".layer").count() == 2
    assert "Explain" in view.locator(".layer").last.inner_text()
    view.locator("button", has_text="Explain").click()
    assert "Observe.signal" in view.locator("#inspect").inner_text()
    page.goto(origin + "/offline/#part/Hub")
    page.wait_for_selector("#body a[download]")
    assert "Local only" in page.inner_text("#body")
    assert not errors, errors


class Fixtures(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path not in routes:
            self.send_error(404)
            return
        self.send_response(200)
        mime = "text/javascript" if self.path.endswith(".js") else "text/html" if self.path.endswith("/") else "text/plain"
        self.send_header("Content-Type", mime + "; charset=utf-8")
        self.end_headers()
        self.wfile.write(routes[self.path].encode())

    def log_message(self, *args):
        pass


with ThreadingHTTPServer(("127.0.0.1", 0), Fixtures) as server, sync_playwright() as pw:
    Thread(target=server.serve_forever, daemon=True).start()
    origin = f"http://127.0.0.1:{server.server_port}"
    browser = pw.chromium.launch(channel="chrome", headless=True)
    for width, height in [(1280, 900), (390, 780), (320, 620)]:
        page = browser.new_page(viewport=dict(width=width, height=height), reduced_motion="reduce")
        check(page)
        page.close()
        print("passed", width, height)
    browser.close()
