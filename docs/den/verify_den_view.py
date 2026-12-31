# bboxy450 Singularity · https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread
import json
import re
import sys
from playwright.sync_api import expect, sync_playwright

root = Path(__file__).resolve().parents[2]
def serve(path):
    ThreadingHTTPServer.request_queue_size = 64
    server = ThreadingHTTPServer(('127.0.0.1', 0),partial(SimpleHTTPRequestHandler,directory=str(path)))
    Thread(target=server.serve_forever,daemon=True).start()
    return 'http://127.0.0.1:'+str(server.server_port)

if '--live' in sys.argv:
    den, site = 'https://den.bboxy450.lol','https://bboxy450.lol'
else:
    den, site = serve(root/'docs/den/public'),serve(root/'site/dist')

with sync_playwright() as p:
    b=p.webkit.launch(headless=True) if '--webkit' in sys.argv else p.chromium.launch(channel='chrome',headless=True)
    for density,w,h in [(2,1360,1018),(1,1024,640),(2,390,780),(1.5,320,620)]:
        page=b.new_page(viewport=dict(width=w,height=h),device_scale_factor=density,reduced_motion='reduce')
        page.set_default_timeout(6000)
        errors=[]
        page.on('pageerror',lambda e:errors.append(str(e)))
        if '--home' in sys.argv:
            # Preview the cover directly from source without building the Rust atlas.
            source = (root/'docs/den/home.html').read_text()
            spell = (root/'docs/den/public/FirstCast.den').read_text()
            page.route(den+'/', lambda route: route.fulfill(content_type='text/html',
                body=source.replace('@GRIMOIRE@', json.dumps(spell))))
        page.goto(den+'/')
        lead = page.locator('.lead')
        assert 'Cast a spell you can check.' in lead.inner_text()
        assert '90 mm shelf' in lead.inner_text()
        assert page.evaluate('document.documentElement.scrollWidth<=innerWidth')
        assert lead.evaluate('e=>e.getBoundingClientRect().bottom<=innerHeight')
        print(w, lead.bounding_box())
        lead.locator('a[href="#blueprint"]').click()
        assert 'Measure the print' in page.inner_text('#blueprint') and 'Pending' in page.inner_text('#blueprint')
        page.locator('#blueprint a[href="/Ripple.den"]').click(trial=True)
        company = page.locator('a[href="https://github.com/bboxy450/bboxy450-grimoire/tree/main/grimoire/company-distillation"]')
        assert company.is_visible() and 'Wheelhouse' in company.inner_text()
        company.click(trial=True)
        assert company.evaluate('a=>a.getBoundingClientRect().right<=innerWidth')
        assert not errors,errors
        if '--home' in sys.argv:
            page.close()
            continue
        page.goto(den+'/architecture/')
        page.wait_for_function("plot.width>300")
        for width,height in [(w,h),(h,w),(w,h)]:
            page.set_viewport_size(dict(width=width,height=height))
            page.wait_for_function("plot.clientWidth===innerWidth && plot.clientHeight===innerHeight && Math.abs(plot.width-innerWidth*devicePixelRatio)<1 && Math.abs(plot.height-innerHeight*devicePixelRatio)<1")
            assert page.evaluate("['header','footer','#tools','nav'].every(q=>document.querySelector(q).getBoundingClientRect().right<=innerWidth+1)")
        page.click('#plus')
        assert page.inner_text('#reset')=='160%'
        page.click('#reset')
        page.fill('#find','System.den')
        page.press('#find','Enter')
        page.click('#body a[href="System.den"]')
        center = page.locator('dialog .bubble[aria-pressed=true] strong, dialog #field:not(.spatial) .tile[aria-pressed=true] strong')
        system, parser = 'System.den', 'Den.den'
        expect(page.locator('dialog h1')).to_have_text(system)
        expect(center).to_have_text(system)
        expect(page.locator('dialog #inspect')).to_contain_text('Trace a role from a Den record')
        page.locator('dialog .bubble.outgoing', has_text=parser).press('Enter')
        expect(page.locator('dialog #inspect')).to_contain_text('Turn hand-editable specifications into checked records')
        expect(center).to_have_text(parser)
        incoming = page.locator('dialog .bubble.incoming', has_text=system)
        incoming.focus()
        expect(page.locator('dialog #inspect h2')).to_have_text(system)
        incoming.press('Enter')
        expect(center).to_have_text(system)
        page.click('dialog #back')
        expect(center).to_have_text(parser)
        page.click('dialog #back')
        expect(center).to_have_text(system)
        page.keyboard.press('Escape')
        assert page.locator('#detail').is_visible()
        for part in ['Mermaid','TermMux']:
            page.goto(den+'/architecture/')
            page.wait_for_function("document.querySelector('#find').oninput !== null")
            page.fill('#find',part+'.den')
            page.press('#find','Enter')
            page.click(f'#body a[href="{part}.den"]')
            pinned = page.locator('dialog summary', has_text='Pinned source')
            expect(pinned).to_be_visible()
            assert not page.locator('dialog .file').first.is_visible()
            pinned.click()
            assert 'Design constraint' in page.inner_text('dialog #inspect')
            assert page.locator('dialog #field').evaluate('el=>el.scrollWidth<=el.clientWidth+1')
            if part=='Mermaid':
                assert page.locator('dialog .file').count()==9
                assert '42 public names' in page.inner_text('dialog .legend')
            else:
                page.fill('dialog input','src/lib.rs')
            row = page.locator('dialog .file:visible').first
            path = row.locator('span').first.inner_text()
            if part=='TermMux':
                assert path=='src/lib.rs'
            row.click()
            inspect = page.locator('dialog #inspect')
            expect(inspect.locator('h2').last).to_have_text(Path(path).name)
            digest = inspect.locator('details', has=page.locator('> summary', has_text='SHA-256'))
            digest.locator('summary').click()
            expect(digest.locator('p')).to_have_text(re.compile('[a-f0-9]{64}'))
            assert digest.locator('p').inner_text() in (root/f'docs/den/public/architecture/{part}.den').read_text()
            center.click()
            expect(inspect.locator('h2').first).to_have_text('Purpose')
            page.click('dialog #source')
            assert page.locator('dialog #code').text_content()==(root/f'docs/den/public/architecture/{part}.den').read_text()
            page.keyboard.press('Escape')
        page.goto(den+'/')
        for name in ['Observatory','Studio','Octopus','Releases','vessel','fit','maker','Website','FirstCast','Ripple']:
            link=page.locator(f'a[href="/{name}.den"]').first
            assert link.count(), name
            page.evaluate('document.documentElement.style.scrollBehavior="auto"')
            link.evaluate("a=>{const parent=a.closest('details'); if(parent)parent.open=true}")
            link.click()
            page.wait_for_selector('dialog .tile, dialog .bubble:visible')
            title = {'vessel':'Ripple','fit':'Fit','maker':'Maker','Website':'Manifestation'}.get(name,name)
            expect(page.locator('dialog #name')).to_have_text(title)
            expect(center).to_have_text(title)
            assert page.locator('dialog #field').evaluate('el=>el.scrollWidth<=el.clientWidth+1'),name
            if name in ['Studio','Releases','Octopus']:
                assert page.locator('dialog #map path').count()==dict(Studio=2,Releases=6,Octopus=7)[name]
            page.locator('dialog .tile[aria-pressed]').last.click()
            page.click('dialog #source')
            expect(page.locator('dialog #name')).to_have_text(name+'.den')
            assert page.locator('#code').text_content()==(root/'docs/den/public'/(name+'.den')).read_text()
            page.click('dialog #graph')
            if name in ('Studio','Observatory'):
                with page.expect_download() as d:
                    page.click('dialog #save')
                assert d.value.path().read_bytes()==(root/'docs/den/public'/(name+'.den')).read_bytes()
            page.click('dialog #close')
        page.goto(den+'/paper.html')
        page.locator('a[href="slots.den"]').first.click()
        page.wait_for_selector('dialog .tile, dialog .bubble:visible')
        assert page.locator('dialog h1').inner_text()=='Slots'
        page.keyboard.press('Escape')
        page.goto(site+'/live/')
        page.click('.bar .graph')
        page.wait_for_selector('dialog .tile, dialog .bubble:visible')
        assert page.locator('dialog .tile').count()==4
        page.keyboard.press('Escape')
        page.click('[data-tab="3"]')
        page.click('#view a')
        page.wait_for_selector('dialog .tile, dialog .bubble:visible')
        assert page.evaluate("document.documentElement.scrollWidth<=innerWidth")
        assert not errors,errors
        print('passed',den,w,h,density)
        page.close()
    b.close()
