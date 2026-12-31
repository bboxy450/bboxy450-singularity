# bboxy450 Singularity · Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Branch retention and request ordering in the shared Den viewer."""
import re
import sys

sys.dont_write_bytecode = True
from verify_graph_focus import root, routes, run, viewer
from playwright.sync_api import expect

shots = root / "target" / "den-bubbles"
shots.mkdir(parents=True, exist_ok=True)
routes["/graph/"] = '<a href="A.den">Open</a><script src="/den-view.js"></script>'
for name, links in dict(A=["B", "./B", "D", "Missing", "//outside.invalid/X"],
                        B=["A", "C"], C=["A"], D=["C"]).items():
    refs = "".join(f'  link "{key}.den"\n' for key in links)
    routes[f"/graph/{name}.den"] = f'recipe {name} {{\n  intent "Read {name}"\n{refs}}}\n'


def check(page, origin):
    errors, requests = [], []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.on("request", lambda r: requests.append(r.url))
    page.goto(origin + "/graph/")
    view = page.locator("dialog")
    space = view.locator("#space")
    width = page.viewport_size["width"]

    def bubble(name):
        return view.locator(".bubble", has=page.get_by_text(name, exact=True))

    def choose(name):
        bubble(name).press("Enter")
        expect(view.locator("#name")).to_have_text(name)

    page.click("a")
    expect(bubble("B")).to_have_count(1)
    assert not any(url.endswith("B.den") for url in requests)
    view.locator("#fit").click()
    if width < 600:
        bubble("B").tap()
    else:
        bubble("B").hover()
        expect(bubble("A")).to_have_class(re.compile("related"))
        expect(bubble("D")).not_to_have_class(re.compile("related"))
        bubble("B").click()
    expect(view.locator("#name")).to_have_text("B")
    view.locator("#mark").click()
    choose("C")
    view.locator("#mark").click()
    expect(bubble("A")).to_have_count(1)
    expect(view.locator(".marked")).to_have_count(2)
    view.locator("#mark").click()
    expect(bubble("B")).to_have_class(re.compile("marked"))
    view.locator("#clear").click()
    expect(view.locator(".marked")).to_have_count(0)
    view.locator("#source").click()
    assert view.locator("#code").text_content() == routes["/graph/C.den"]
    view.locator("#graph").click()
    position = bubble("C").evaluate("b=>[b.offsetLeft,b.offsetTop]")
    choose("D")
    expect(bubble("C")).to_have_count(1)
    expect(bubble("C")).to_be_visible()
    assert bubble("C").evaluate("b=>[b.offsetLeft,b.offsetTop]") == position
    view.locator("#fit").click()
    page.screenshot(path=shots / f"branches-{width}.png")
    choose("B")
    view.locator("#collapse").click()
    expect(bubble("C")).to_have_count(1)
    expect(bubble("C")).to_be_visible()
    choose("D")
    view.locator("#collapse").click()
    expect(bubble("C")).to_be_hidden()
    view.locator("#home").click()
    expect(view.locator("#name")).to_have_text("A")
    box = space.bounding_box()
    x, y = box["x"]+20, box["y"]+20
    before = bubble("A").bounding_box()
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x+32, y+30)
    page.mouse.up()
    assert bubble("A").bounding_box()["x"] > before["x"]+25
    view.locator("#plus").click()
    assert bubble("A").bounding_box()["width"] > before["width"]
    if width < 600:
        touch = page.context.new_cdp_session(page)
        size = bubble("A").bounding_box()["width"]
        for kind, delta in [("touchStart", 30), ("touchMove", 62), ("touchEnd", 0)]:
            points = [dict(x=box["x"]+box["width"]/2+side*delta, y=y+65, id=i)
                      for i, side in enumerate([-1, 1])] if delta else []
            touch.send("Input.dispatchTouchEvent", dict(type=kind, touchPoints=points))
        assert bubble("A").bounding_box()["width"] > size*1.5
        touch.detach()
    bubble("Missing").press("Enter")
    expect(view.locator("#inspect")).to_contain_text("Could not open")
    expect(bubble("A")).to_have_count(1)
    expect(view.locator("#inspect")).to_contain_text("Read A")
    # Hold the body after headers arrive, even if the viewer aborts the fetch.
    page.add_init_script("""{
        const fetch = window.fetch
        window.fetch = async (...args) => {
            const response = await fetch(...args)
            if (new URL(args[0]).pathname === '/graph/B.den') {
                const text = await response.text()
                response.text = () => new Promise(resolve => {
                    window.release = () => { window.release = null; resolve(text) }
                })
            }
            return response
        }
    }""")
    for action in ["home", "collapse", "close", "broken"]:
        if action == "broken":
            # Removing the ticket check must let a late B replace the return to A.
            page.route("**/den-view.js", lambda route: route.fulfill(
                content_type="text/javascript", body=viewer.replace("ticket!==pending||", "")))
        if action in ["home", "broken"]:
            page.reload()
        else:
            view.locator("#close").click()
        page.click("a")
        expect(view.locator("#name")).to_have_text("A")
        expect(view.locator(".marked")).to_have_count(0)
        if action == "close":
            view.locator("#mark").click()
        start = requests.count(origin + "/graph/B.den")
        bubble("B").press("Enter")
        bubble("B").press("Enter")
        page.wait_for_function("typeof release === 'function'")
        assert requests.count(origin + "/graph/B.den") == start + 1
        view.locator("#home" if action == "broken" else "#" + action).click()
        if action == "close":
            page.click("a")
            expect(view.locator("#name")).to_have_text("A")
        page.evaluate("async () => { release(); await new Promise(requestAnimationFrame) }")
        if action == "broken":
            expect(view.locator("#name")).to_have_text("B")
            continue
        expect(view.locator("#name")).to_have_text("A")
        expect(view.locator(".marked")).to_have_count(0)
        expect(bubble("C")).to_have_count(0)
        if action == "collapse":
            expect(bubble("B")).to_be_hidden()
    assert not errors and all(url.startswith(origin+"/") for url in requests), errors


run(check)
