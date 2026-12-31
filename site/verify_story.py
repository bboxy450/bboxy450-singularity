# bboxy450 Singularity · Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread
import re
import sys
from playwright.sync_api import sync_playwright

root = Path(__file__).resolve().parent
if len(sys.argv) == 1:
    ThreadingHTTPServer.request_queue_size = 64
    server = ThreadingHTTPServer(('127.0.0.1', 0), partial(SimpleHTTPRequestHandler, directory=str(root/'dist')))
    Thread(target=server.serve_forever, daemon=True).start()
    base = 'http://127.0.0.1:' + str(server.server_port)
else:
    base = sys.argv[1].rstrip('/')
version = re.search(r"const VERSION = '([0-9]+\.[0-9]+\.[0-9]+)'", (root/'site.js').read_text())[1]
archive = f'https://github.com/bboxy450/releases/releases/download/singularity-v{version}/bboxy450-singularity-{version}-macos-arm64.zip'
with sync_playwright() as p:
    browser = p.chromium.launch(channel='chrome', headless=True)
    for width in [1360,390,320]:
        page = browser.new_page(viewport=dict(width=width,height={1360:860,390:780,320:620}[width]))
        page.set_default_timeout(6000)
        errors = []
        page.on('pageerror', lambda e: errors.append(str(e)))
        page.on('requestfailed', lambda r: print(r.url, r.failure))
        page.goto(base+'/',wait_until='domcontentloaded')
        link = page.locator('a[href="/live/"]')
        assert not errors, errors
        link.wait_for(state='visible')
        assert page.locator('.dl-btn').bounding_box()['x']+page.locator('.dl-btn').bounding_box()['width'] <= width+1
        story = page.locator('.story')
        assert 'The chat ends. The work stays.' in story.inner_text()
        assert 'Scripted replay' in story.inner_text() and 'Nyx' in story.inner_text()
        assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
        assert story.evaluate('e=>e.getBoundingClientRect().top>=0 && e.scrollWidth<=e.clientWidth')
        assert page.locator('#app').bounding_box()['height'] > page.viewport_size['height']/2
        print(width, story.bounding_box(), page.locator('#app').bounding_box())
        page.locator('.playback').click(trial=True)
        page.locator('a[href="https://den.bboxy450.lol/#artifacts"]').click(trial=True)
        company = page.locator('a[href="https://github.com/bboxy450/bboxy450-grimoire/tree/main/grimoire/company-distillation"]')
        assert company.is_visible() and 'Wheelhouse' in company.inner_text()
        company.click(trial=True)
        assert company.evaluate('a=>a.getBoundingClientRect().right<=innerWidth')
        page.click('.dl-btn')
        assert page.locator('.dl .opt.sel').get_attribute('href') == archive
        page.keyboard.press('Escape')
        link.click()
        page.wait_for_selector('#jobs button')
        assert not errors, errors
        assert page.evaluate('document.documentElement.scrollWidth') <= width
        assert page.locator('#jobs button').count() == 3
        assert page.locator('#digest').inner_text() == 'bb057cf0c740bc6a7a8586a59e99664a49d1e788c396c3bf93b017d7b6fcdfff'
        assert page.locator('.primary').get_attribute('href').endswith('/v2026.12.30/Singularity.iso')
        page.locator('#scrub').press('End')
        assert page.locator('#next').inner_text() == 'Run complete'
        page.locator('#scrub').press('Home')
        for i in range(3):
            page.locator('#jobs button').nth(i).click()
            page.locator('[data-tab="0"]').click()
            assert ['ELF 64-bit','226553 sectors','virtual USB first frame verified'][i] in page.locator('#view').inner_text()
            page.locator('[data-tab="1"]').click()
            assert ['TemporaryDirectory','subprocess.run','blank display'][i] in page.locator('#view').inner_text()
            page.locator('[data-tab="2"]').click()
            assert page.locator('.event').count()==22
            assert 'session_closed' in page.locator('.event').last.inner_text()
        page.locator('[data-tab="3"]').click()
        assert 'grimoire Singularity' in page.locator('#view').inner_text()
        page.locator('[data-tab="0"]').click()
        page.locator('summary').last.click()
        assert 'python3 lab/live/runner.py' in page.locator('#view').inner_text()
        page.select_option('#speed', label='32×')
        page.click('#play')
        page.wait_for_function("document.querySelector('#clock').value==='112.172 s'")
        page.click('#play')
        page.click('#play')
        assert page.locator('#play').inner_text().endswith('Play')
        for i,t in enumerate(['34.559867','30.566260']):
            page.locator('[data-fw]').nth(i).click()
            assert t in page.locator('#serial').inner_text()
            page.wait_for_function("document.querySelector('#shot').naturalWidth===1024")
        assert page.evaluate('document.documentElement.scrollWidth') <= width
        assert not errors, errors
        print(base,width,'3 profiles, 66 events, Python, graph, replay, both frames passed')
        page.close()
    browser.close()
