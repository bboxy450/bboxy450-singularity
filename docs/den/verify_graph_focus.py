# bboxy450 Singularity · Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Exercise the shared viewer without network access or generated site trees."""
import json
import os
import re
import sys
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread

try:
    from playwright.sync_api import sync_playwright
except ModuleNotFoundError:
    os.execvp("uv", ["uv", "run", "--offline", "--with", "playwright", "python", sys.argv[0]])

root = Path(__file__).resolve().parents[2]
viewer = (root / "docs/den/public/den-view.js").read_text()
atlas = (root / "crates/bboxy450-den/atlas.html").read_text()
parts, routes = {}, {"/den-view.js": viewer, "/architecture/": atlas}
digest = "a" * 64
files = [[f"src/{i}.rs", digest, "Notes", ["api"], [f"test_{i}"]] for i in range(12)]
pin = "https://github.com/bboxy450/.bboxy-example/blob/" + "c"*40 + "/tasks/music.den"
d8 = ("https://github.com/bboxy450/.bboxy-bboxy450-singularity/blob/"
      "2aab6c513b02791030d08a15d14c4336020131a6/specs/terminal-core.md#L125-L135")
history = [dict(date="2026-01-01", kind="task", title="Mix <voices>", url=pin, via="Task trailer"),
           dict(date="2026-02-01", kind="decision", title="D8", url=d8, via="Linked task"),
           dict(date="2026-03-01", kind="task", title="Wrong host", url=pin.replace("github.com", "github.com.invalid"), via="Mention"),
           dict(date="2026-04-01", kind="task", title="Moving branch", url=pin.replace("c"*40, "main"), via="Mention"),
           dict(date="2026-05-01", kind="task", title="Use stereo", url="javascript:alert(1)", via="Linked task")]
history.extend([
    dict(date=None, dateBasis="snapshot", snapshotDate="2026-06-10", omitted=3,
         kind="task", title="Undated <img>", url=pin, via="Mention"),
    dict(date="2026-06-02", dateBasis="created", snapshotDate="2026-06-10", omitted=3,
         kind="task", title="Created", url=pin, via="Mention"),
])
files[11].append(history)
body = "\n".join(["Source https://github.com/bboxy450/example/blob/" + "b"*40 + "/src",
                  "Declared dependencies", json.dumps({
                      "sound": ["all dependencies", "cfg(unix) dev-dependencies"],
                      "generator": ["all build-dependencies"]}), "Coverage and limits", "[]", "",
                  "Rust source ledger [path,sha256,module notes,public names,test examples,history]",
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
    record(key, key, [], f"Process input {i}" if i else "", "Voice input" if i in (47, 48) else "")
parts["Hub"]["relations"] = [
    {"from": "Hub.den", "line": i+4, "mode": "link", "request": k+".den", "to": k+".den"}
    for i, k in enumerate(keys)
]
# The request is evidence, never a URL or markup. Navigation uses only the resolved ID.
parts["Hub"]["relations"][1]["request"] = '../outside.den <img src="/unexpected">'
parts["Hub"].update(files=["src/11.rs"], models=[], history={"src/11.rs": history},
                    url="https://github.com/bboxy450/example/blob/" + "b"*40 + "/")
routes["/architecture/map.json"] = json.dumps(dict(
    parts=parts, edges=[[k, d, "link"] for k, v in parts.items() for d in v["deps"]], prompt=""
))
routes["/offline/"] = atlas.replace('id="atlas">null', 'id="atlas">' + json.dumps(dict(
    title="Offline", parts={"Hub": dict(parts["Hub"], deps=[], relations=[], files=[], history={}, body="Local only\n"+body)},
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


def check_history(panel):
    panel.get_by_text("Notes", exact=True).wait_for()
    text = panel.inner_text()
    assert text.index("Notes") < text.index("2026-01-01") < text.index("2026-02-01")
    assert "Date unknown" in text and "snapshot 2026-06-10" in text and "2026-06-02 (created)" in text
    assert text.count("Sample · 3 additional task sources") == 1 and "null" not in text
    assert "Task trailer" in text and "Use stereo" in text and "decision" in text
    assert panel.get_by_text("Mix <voices>", exact=True).get_attribute("href") == pin
    assert panel.get_by_text("D8", exact=True).get_attribute("href") == d8
    for title in ["Wrong host", "Moving branch", "Use stereo"]:
        assert panel.get_by_text(title, exact=True).get_attribute("href") is None
    assert not panel.locator('a[href^="javascript:"]').count()


def check(page, origin):
    page.add_init_script("""{
        const draw = CanvasRenderingContext2D.prototype.fillText
        window.labels = []
        CanvasRenderingContext2D.prototype.fillText = function(...args) {
            labels.push([args[0],args.length,this.textAlign])
            return draw.apply(this,args)
        }
    }""")
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.set_default_timeout(3000)
    held = []
    page.route("**/den-view.js", held.append)
    url = origin + "/architecture/#part/Hub"
    link = page.locator('#body a[href="Hub.den"]')
    for failure in (True, False):
        page.goto(url, wait_until="commit")
        link.wait_for()
        assert held
        page.click("#plus")
        assert page.inner_text("#reset") == "160%"
        # Observe native modified clicks without opening another browser tab.
        assert link.evaluate("""a => {
            let native
            window.addEventListener('click', e => {
                native = !e.defaultPrevented
                e.preventDefault()
            }, {once:true})
            a.dispatchEvent(new MouseEvent('click', {bubbles:true,cancelable:true,metaKey:true}))
            return native
        }""")
        link.click()
        assert page.url == url, page.url
        if failure:
            held.pop().abort()
            page.wait_for_url("**/architecture/Hub.den")
            assert "recipe Internal" in page.inner_text("body")
        else:
            held.pop().continue_()
    page.unroute("**/den-view.js")
    view = page.locator("dialog")
    center = view.locator(".bubble[aria-pressed=true]")
    assert center.locator("strong").inner_text() == "Hub.den"
    assert "Combine inputs" in center.get_attribute("title")
    assert "1 Rust file ·" in page.locator("#body").text_content()
    assert page.locator("#body h2").text_content() == "Hub.den"
    assert "Combine inputs" in view.locator("#inspect").inner_text()
    assert "Internal" not in view.locator(".viewer").inner_text() and not view.locator(".file").first.is_visible()
    for panel in [page.locator("#body"), view.locator("#inspect")]:
        assert '../outside.den <img src="/unexpected"> → Unit1.den' in panel.inner_text()
        assert not panel.locator("img").count()
        for i in [47, 48]:
            assert f"Hub.den:{i+4} · link Unit{i}.den → Unit{i}.den" in panel.inner_text()
    links = view.locator(".bubble.outgoing")
    assert links.nth(1).locator("strong").inner_text() == "Unit1.den"
    assert links.count() == 49 and view.locator(".bubble.incoming").count() == 1
    geometry = """field => {
        const center = field.querySelector('.bubble[aria-pressed=true]').getBoundingClientRect()
        const box = field.getBoundingClientRect()
        const tiles = [...field.querySelectorAll('.bubble.outgoing')].map(b=>b.getBoundingClientRect())
        return Math.abs(center.x+center.width/2-box.x-box.width/2)<3 &&
          tiles.concat(center,field.querySelector('.incoming').getBoundingClientRect()).every(
            (t,i,all)=>Math.abs(t.width-t.height)<1 && getComputedStyle(field.querySelector('.bubble')).borderRadius==='50%' &&
              all.slice(0,i).every(u=>Math.hypot(u.x-t.x,u.y-t.y)>=t.width))
    }"""
    field = view.locator("#space")
    assert field.evaluate(geometry)
    page.screenshot(path=root / "target" / f"hub-{page.viewport_size['width']}.png")
    # Broken controls for a displaced selection and colliding neighbors.
    for tile, shift in [(center, "translateX(15px)"), (links.nth(1), "translate(-102px,-177px)")]:
        tile.evaluate("(el, shift) => el.style.transform = shift", shift)
        assert not field.evaluate(geometry)
        tile.evaluate("el => el.style.removeProperty('transform')")
    assert field.evaluate(geometry)
    assert "link →" in view.locator(".incoming").inner_text()
    assert "→ depends on" in links.first.inner_text()
    assert view.locator("svg path").count() >= 2
    assert "Unit48.den" in links.last.inner_text()
    assert "Process input 48" in links.last.get_attribute("title")
    for role, package in [("dependencies", "sound"), ("dev-dependencies", "sound"), ("build-dependencies", "generator")]:
        assert package in view.locator("#inspect details").filter(
            has=page.locator("summary", has_text=re.compile("^" + role + " ·"))).last.text_content()
    links.last.focus()
    assert "Process input 48" in view.locator("#inspect").inner_text()
    links.last.press("Enter")
    page.wait_for_selector("dialog h1:text-is('Unit48.den')")
    assert "Hub.den" in view.locator(".incoming", has_text="Hub.den").inner_text()
    view.locator("#back").click()
    links.first.press("Enter")
    page.wait_for_selector("dialog h1:text-is('Unit0.den')")
    assert "Purpose unavailable" in view.locator(".viewer").inner_text()
    view.locator("#back").click()
    view.locator("summary", has_text="Pinned source").click()
    view.locator("input").fill("test_11")
    assert view.locator(".file:visible").count() == 1
    view.locator(".file:visible").click()
    check_history(view.locator("#inspect"))
    view.locator("input").fill("test_0")
    view.locator(".file:visible").click()
    assert "History unavailable" in view.locator("#inspect").inner_text()
    assert digest in view.locator("#inspect").text_content()
    view.locator("#source").click()
    assert view.locator("#code").text_content() == routes["/architecture/Hub.den"]
    with page.expect_download() as download:
        view.locator("#save").click()
    assert download.value.path().read_text() == routes["/architecture/Hub.den"]
    page.keyboard.press("Escape")
    assert page.url.endswith("#part/Hub")
    page.fill("#find", "Combine inputs")
    page.press("#find", "Enter")
    assert page.locator("#body h2").inner_text() == "Hub.den"
    page.fill("#find", "Sound mixer")
    page.press("#find", "Enter")
    assert page.locator("#body h2").inner_text() == "Hub.den"
    assert page.evaluate("""labels.every(([,n])=>n===3) && ['center','left'].every(
        align=>labels.some(([s,,a])=>s==='Hub.den' && a===align))""")
    page.goto(origin + "/architecture/#part/Hub/0")
    page.get_by_text("Mix <voices>", exact=True).wait_for()
    check_history(page.locator("#body"))
    page.route("**/architecture/Hub.den", lambda route: route.abort())
    page.reload()
    page.get_by_text("Mix <voices>", exact=True).wait_for()
    assert "Combine inputs" in page.inner_text("#body")
    page.goto(origin + "/live/")
    page.click("a")
    page.wait_for_selector("dialog .tile")
    assert view.locator(".tile").count() == 4
    page.keyboard.press("Escape")
    page.click("text=Manifest")
    view.locator(".bubble.outgoing").first.focus()
    page.wait_for_function("""() => document.querySelector('dialog div').shadowRoot
        .querySelector('#inspect p').textContent !== 'Purpose unavailable'""")
    assert "servitor" in view.locator(".outgoing").first.inner_text()
    page.keyboard.press("Escape")
    page.click("text=Company")
    view.locator("h1", has_text="Keep a promise").wait_for()
    requests = []
    page.on("request", lambda r: requests.append(r.url))
    for ref in ["promise", "kb:client/terms"]:
        item = view.locator(".bubble.outgoing", has_text=ref)
        item.focus()
        item.press("Enter")
        assert "Unresolved" in view.locator("#inspect").inner_text()
    assert not requests
    assert view.locator(".layer").count() == 3
    assert view.locator("#map path").count() == 2
    assert "Explain" in view.locator(".layer").last.inner_text()
    view.locator("button", has_text="Explain").click()
    assert "Observe.signal" in view.locator("#inspect").inner_text()
    page.goto(origin + "/offline/#part/Hub")
    page.wait_for_selector("#body a[download]")
    assert "Local only" in page.inner_text("#body")
    page.get_by_text("src/11.rs", exact=True).click()
    check_history(page.locator("#body"))
    page.goto(origin + "/offline/#part/Hub/0")
    page.get_by_text("History unavailable", exact=True).wait_for()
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


def run(test):
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixtures) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        origin = f"http://127.0.0.1:{server.server_port}"
        browser = pw.chromium.launch(channel="chrome", headless=True)
        for width, height in [(1280, 900), (390, 780), (320, 620)]:
            page = browser.new_page(viewport=dict(width=width, height=height), has_touch=width<600, reduced_motion="reduce")
            test(page, origin)
            page.close()
            print("passed", width, height)
        browser.close()


if __name__ == "__main__":
    run(check)
