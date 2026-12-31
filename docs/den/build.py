# bboxy450-singularity · https://github.com/bboxy450/bboxy450-singularity
# Credit reuse accurately https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
from pathlib import Path
import json
import subprocess
import tempfile
from markdown import Markdown

here = Path(__file__).resolve().parent
public = here / "public"
source = (public / "slots.den").read_text()
vectors = json.loads((public / "vectors.json").read_text())
with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "slots.den"
    for case in vectors["cases"]:
        sample = source
        for before, after in case.get("replace", []):
            assert before in sample
            sample = sample.replace(before, after)
        path.write_text(sample)
        proc = subprocess.run(["target/debug/bboxy450-den", "check", "--json", path],
                              capture_output=True, text=True)
        report = json.loads(proc.stdout)["report"]
        assert proc.returncode == case["exit"], (case, report)
        if case["exit"]:
            assert case["code"] in [d["code"] for d in report["diagnostics"]], report
        else:
            row, = report["records"]
            assert [row["states"], row["transitions"]] == case["counts"]
        print(case["name"], proc.returncode)

graph = json.loads(subprocess.check_output([
    "target/debug/bboxy450-den", "graph", public / "context.den",
    "--bind", "model:slots", public / "slots.den",
    "--choose", "Which cases exercise the slot bounds?", "cases:v1",
    "--bind", "cases:v1", public / "vectors.json",
]))
machine, data, recipe = graph["nodes"]
assert [e["mode"] for e in graph["edges"]] == ["link", "den", "infer"]
assert graph["edges"][2]["to"] == data["id"] == "cases:v1"
assert json.loads(data["text"]) == vectors
assert [c["call"] for c in machine["next"]["choices"] if c["outcome"] == "accepted"] == ["Pick(1)"]
assert graph["root"] == recipe["id"]

manual = (here.parents[1] / "crates/bboxy450-den/README.md").read_text()
manual = manual[manual.index("## A complete spec"):]
paper = (here / "paper.md").read_text().replace("@SLOTS@", source.strip())
paper = paper.replace("@CONTEXT@", "\n".join(line for line in (public / "context.den").read_text().splitlines() if not line.startswith("//")))
paper = paper.replace("@VESSEL@", (public / "vessel.den").read_text().split("module works.Ripple", 1)[-1].strip())
md = Markdown(extensions=["fenced_code", "tables", "toc", "sane_lists"],
              extension_configs={"toc": {"toc_depth": "2"}})
paper = paper.replace("@FIGURE@", '<figure><svg viewBox="0 0 580 122" role="img" aria-label="Pick one moves from zero zero to one one. Pick zero returns. Repeated choices leave the state unchanged.">\n<defs><marker id="tip" markerWidth="7" markerHeight="7" refX="6" refY="3" orient="auto"><path d="M0 0L6 3L0 6Z" fill="#124aff"/></marker></defs>\n<g fill="none" stroke="currentColor" stroke-width="1.6"><circle cx="133" cy="61" r="39"/><circle cx="447" cy="61" r="39"/>\n<g stroke="#124aff" marker-end="url(#tip)"><path d="M169 45Q290 8 411 45"/><path d="M411 77Q290 114 169 77"/><path d="M101 39C36 -13 36 135 101 83"/><path d="M479 39C544 -13 544 135 479 83"/></g></g>\n<g text-anchor="middle" font-size="19" fill="currentColor"><text x="133" y="67">(0, 0)</text><text x="447" y="67">(1, 1)</text><text x="290" y="19">Pick(1)</text><text x="290" y="117">Pick(0)</text><text x="29" y="67">0</text><text x="551" y="67">1</text></g></svg>\n<figcaption>Figure 1. The complete reachable graph of the two-slot experiment.</figcaption></figure>')
article = md.convert(paper + "\n\n## Appendix A. Compiler reference\n\n" + manual)
page = (here / "template.html").read_text().replace("@TOC@", md.toc).replace("@BODY@", article)
(public / "paper.html").write_text(page)
# Keep the example task order and published checks aligned with the build below.
book = json.loads(subprocess.check_output([
    "target/debug/bboxy450-den", "graph", public / "Ripple.den"
]))
steps = book["nodes"][0]["steps"]
assert [(s["name"], s["needs"]) for s in steps] == [
    ("Fit", []), ("Shape", ["Fit.width"]), ("Measure", ["Shape.mesh"])]
grimoire = public / "FirstCast.den"
game = json.loads(subprocess.check_output(["target/debug/bboxy450-den", "graph", grimoire]))
assert [step["name"] for step in game["nodes"][0]["steps"]] == [
    "Ask", "Engine", "Project", "Play", "Test", "Deliver"]
page = (here / "home.html").read_text()
assert page.count("@GRIMOIRE@") == 1
(public / "index.html").write_text(page.replace("@GRIMOIRE@", json.dumps(grimoire.read_text()).replace("<", "\\u003c")))
(public / "Moon.den").write_bytes((here.parents[1] / "crates/bboxy450-den/Moon.den").read_bytes())

# Ripple is the physical host for the published manifest. Dimensions in mm.
from math import cos, sin, pi, sqrt
from collections import Counter
import struct

graph = json.loads(subprocess.check_output([
    str(here.parents[1] / "target/debug/bboxy450-den"), "graph", "vessel.den",
    "--bind", "maker.den", "maker.den", "--bind", "fit.den", "fit.den",
    "--choose", "Which shelf is it for?", "shelf.txt", "--bind", "shelf.txt", "shelf.txt"
], cwd=public))
maker, data, ward, manifest = graph["nodes"]
assert [n["kind"] for n in graph["nodes"]] == ["agent", "data", "machine", "manifest"]
shelf = json.loads(data["text"])
widths = shelf["widths_mm"]
choices = ward["next"]["choices"]
assert [c["call"] for c in choices] == [f"Select({i})" for i in range(len(widths))]
assert [c["outcome"] == "rejected" for c in choices] == [w > shelf["limit_mm"] for w in widths]
width, = [w for w, c in zip(widths, choices) if c["outcome"] == "accepted"]
(public / "ripple.json").write_text(json.dumps(graph, indent=2) + "\n")

N, H = 144, 120
def ring(z, inset=0):
    u = z / H
    base = 28 + 13*sin(pi*u)**2 - 6*sin(pi*u)
    def point(a):
        r = base + 3.5*cos(12*(a - 1.18*u)) - inset
        return r*cos(a), r*sin(a), z
    return [point(2*pi*i/N) for i in range(N)]

outer = [ring(z) for z in range(0,H+1,2)]
inner = [ring(z, 2.4) for z in range(H,1,-2)]
scale = width / (2*max(sqrt(x*x+y*y) for line in outer for x,y,z in line))
rings = [[(scale*x, scale*y, z) for x,y,z in line] for line in outer+inner]
faces = []
for lo, hi in zip(rings,rings[1:]):
    for i in range(N):
        faces.extend([(lo[i-1],lo[i],hi[i]), (lo[i-1],hi[i],hi[i-1])])
for i in range(N):
    faces.extend([((0,0,0),rings[0][i],rings[0][i-1]),
                  ((0,0,2),rings[-1][i-1],rings[-1][i])])
edges = Counter()
with (public/"ripple.stl").open("wb") as out:
    out.write(struct.pack("<80sI",b"Ripple / Den / https://den.bboxy450.lol/ / mm",len(faces)))
    for a,b,c in faces:
        edges.update([(a,b),(b,c),(c,a)])
        u,v = [tuple(x-y for x,y in zip(pt,a)) for pt in (b,c)]
        normal = [u[i-2]*v[i-1]-u[i-1]*v[i-2] for i in range(3)]
        length = sqrt(sum(t*t for t in normal))
        assert length > 0
        out.write(struct.pack("<12fH",*(t/length for t in normal),*a,*b,*c,0))
assert all(n == edges[b,a] == 1 for (a,b),n in edges.items())
print("Ripple", width, "mm diameter", H, "mm tall", len(faces), "triangles, paired edges")

# Project the same rings for the page. Draw each layer over the preceding one.
svg = ['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 510">',
       '<g fill="none" stroke="#fff" stroke-width=".7"><circle cx="240" cy="248" r="213"/><circle cx="240" cy="248" r="205"/><path d="M240 5V490M8 248H472M76 84L404 412M404 84L76 412" stroke-dasharray="2 5"/></g>']
def project(pt):
    x,y,z=pt
    return f"{240+3.1*x:.1f},{434-3*z+0.82*y:.1f}"
for line in rings[:len(outer)]:
    svg.append('<polygon fill="#124aff" stroke="#fff" stroke-width="1" points="'+' '.join(map(project,line))+'"/>')
for i in range(N//2+1):
    svg.append('<polyline fill="none" stroke="#fff" stroke-width=".48" points="'+' '.join(project(line[i]) for line in rings[:len(outer)])+'"/>')
svg.append('<polygon fill="#124aff" stroke="#fff" stroke-width="2" points="'+' '.join(map(project,rings[len(outer)]))+'"/>')
svg.append('<path fill="#fff" d="M25 235l3 10 10 3-10 3-3 10-3-10-10-3 10-3zM455 235l3 10 10 3-10 3-3 10-3-10-10-3 10-3z"/></svg>')
(public/"ripple.svg").write_text("".join(svg))

for name, count in [('Moon',2), ('Broken',3)]:
    result = subprocess.run(['target/debug/bboxy450-den','check','--json',public/(name+'.den')],text=True,capture_output=True)
    verdict=json.loads(result.stdout)['report']
    spec,=verdict['records']
    assert spec['states']==spec['transitions']==count and result.returncode==count-2
    if count==3:
        assert verdict['diagnostics'][0]['code']=='X601'
        assert verdict['diagnostics'][0]['message'].count('Bite takes hungry')==2
(public/'llms-full.txt').write_text('\n\n'.join([(public/'llms.txt').read_text(),manual.replace('bboxy450-den ', 'e-den '),paper,(public/'architecture/System.den').read_text()]))

# Verify the design inputs and a broken control for asynchronous selection.
model = public / 'Selection.den'
check = ['target/debug/bboxy450-den', 'check', '--json']
result = json.loads(subprocess.check_output([*check, model]))['report']['records'][0]
assert (result['states'], result['transitions']) == (4,16)
with tempfile.TemporaryDirectory() as tmp:
    mutant = Path(tmp)/model.name
    mutant.write_text(model.read_text().replace('manual == 0 && shown', 'shown'))
    bad = subprocess.run([*check,mutant],capture_output=True)
    assert bad.returncode==1 and b'X601' in bad.stdout and b'SELECT_001' in bad.stdout
assets = ['Selection.den','ink.css','architecture/map.json']
bindings = [arg for name in assets for arg in ('--bind',name,public/name)]
design = json.loads(subprocess.check_output(['target/debug/bboxy450-den','graph', public/'Website.den',*bindings]))
assert [e['to'] for e in design['edges'] if e['mode']!='link']==assets
page=(here.parents[1]/'crates/bboxy450-den/atlas.html').read_text()
assert page.count('<canvas ')==page.count('type="search"')==1
assert page == (public/'architecture/index.html').read_text()
for html in public.rglob('*.html'):
    assert 'id="pause"' not in html.read_text() and '>Pause<' not in html.read_text(), html
ink=(public/'ink.css').read_text().split('--ink:#')[1][:6]
channels=[int(ink[i:i+2],16)/255 for i in (0,2,4)]
linear=[v/12.92 if v<=.04045 else ((v+.055)/1.055)**2.4 for v in channels]
contrast=1.05/(.05+sum(v*k for v,k in zip(linear,(.2126,.7152,.0722))))
assert contrast>=4.5
print(f'Website.den · selection 4/16 · mutation X601 · white/ink {contrast:.2f}:1')

# Keep the installation surface in sync with the compiled design record.
home = (public / 'index.html').read_text()
install = home.split('id="cast"', 1)[1].split('</section>', 1)[0]
assert '<select' not in install and install.count('data-build=') == 4
assert '<details id="builds" open>' in install and install.count('/SHA256SUMS"') == 1
assert install.count('<details') == 1 and install.count('id="copyRun"') == 1
assert width == 90 and 'Measure the print<span>Pending' in home
assert 'href="/FirstCast.den"' in install and 'id="idea"' in install
assert 'class="portal"' in home and '↗' not in home.split('class="portal"')[1].split('</section>')[0]

repo = "https://github.com/bboxy450/bboxy450-den"
release = f"{repo}/releases/download/v0.5.0/"
downloads = ["SHA256SUMS", "SHA256SUMS.asc"]
downloads.extend(f"e-den-{platform}.zip" for platform in ("macos-arm64", "macos-x64", "linux-x64", "windows-x64"))
links = [release + asset for asset in downloads] + [f"{repo}/tree/v0.5.0", "https://github.com/bboxy450/bboxy450-grimoire/tree/main/grimoire/company-distillation"]

def complete_install(html):
    return "<span>v0.5.0</span>" in html and all(html.count(f'href="{link}"') == 1 for link in links) and all(
        f"e-den Observatory.den --replay R123 {flag}" in html
        for flag in ("--artifacts --json", "--artifact Observatory_Measure", "--check-file Observatory_Measure --json")
    )

assert complete_install(install)
for broken in ("v0.5.0", "SHA256SUMS.asc", "company-distillation", "--check-file"):
    assert not complete_install(install.replace(broken, "missing", 1)), broken
for sample in ("Studio.den", "Octopus.den", "Releases.den", "Observatory.den"):
    assert f'href="/{sample}"' in install and (public / sample).is_file()
