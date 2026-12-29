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

manual = (here.parents[1] / "crates/bboxy450-den/README.md").read_text()
manual = manual[manual.index("## A complete spec"):]
paper = (here / "paper.md").read_text().replace("@SLOTS@", source.strip())
md = Markdown(extensions=["fenced_code", "tables", "toc", "sane_lists"],
              extension_configs={"toc": {"toc_depth": "2"}})
article = md.convert(paper + "\n\n## Appendix A. Compiler reference\n\n" + manual)
page = (here / "template.html").read_text().replace("@TOC@", md.toc).replace("@BODY@", article)
(public / "index.html").write_text(page)
