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
md = Markdown(extensions=["fenced_code", "tables", "toc", "sane_lists"],
              extension_configs={"toc": {"toc_depth": "2"}})
article = md.convert(paper + "\n\n## Appendix A. Compiler reference\n\n" + manual)
page = (here / "template.html").read_text().replace("@TOC@", md.toc).replace("@BODY@", article)
(public / "index.html").write_text(page)
