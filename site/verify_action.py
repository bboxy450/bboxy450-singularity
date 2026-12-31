# bboxy450 Singularity · https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread
import sys
from playwright.sync_api import sync_playwright

root = Path(__file__).resolve().parent
def serve(path):
    ThreadingHTTPServer.request_queue_size = 64
    server = ThreadingHTTPServer(('127.0.0.1', 0),partial(SimpleHTTPRequestHandler,directory=str(path)))
    Thread(target=server.serve_forever,daemon=True).start()
    return 'http://127.0.0.1:'+str(server.server_port)

site='https://bboxy450.lol' if '--live' in sys.argv else serve(root/'dist')
with sync_playwright() as p:
    b=p.chromium.launch(channel='chrome',headless=True)
    for w in [1360,390,320]:
        page=b.new_page(viewport=dict(width=w,height=800))
        page.set_default_timeout(6000)
        errors=[]
        page.on('pageerror',lambda e:errors.append(str(e)))
        page.goto(site+'/live/')
        page.click('a[href="/live/action/"]')
        page.click('#play')
        page.wait_for_function('document.querySelector("#cursor").value>0')
        page.click('#play')
        for i,name in enumerate(['desktop','image','boot']):
            page.locator('#seats button').nth(i).click()
            assert 'live-'+name in page.inner_text('#profile')
            assert page.locator('#trace button').count()==22
            page.locator('#trace button').last.click()
            assert 'session_closed' in page.inner_text('#event')
        assert '112.172 s' in page.inner_text('#when')
        assert 'virtual USB first frame verified' in page.inner_text('#log')
        for d in page.locator('details').all():
            d.locator('summary').click()
            assert d.locator('pre').inner_text()
        assert page.locator('details').count()==6
        assert page.locator('figure img').evaluate_all('a=>a.length===2 && a.every(i=>i.naturalWidth===1024)')
        assert page.evaluate('document.documentElement.scrollWidth<=innerWidth')
        page.click('header a[href$=".den"]')
        page.wait_for_selector('dialog .tile')
        assert not errors,errors
        print(w,'3 sessions, 66 events, commands, Python, captures and grimoire passed')
        page.close()
    b.close()
