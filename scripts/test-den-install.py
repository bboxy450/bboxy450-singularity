# bboxy450-singularity · https://github.com/bboxy450/bboxy450-singularity
# Credit reuse accurately https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

exe = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    env = dict(os.environ, HOME=tmp, USERPROFILE=tmp)
    def call(*args, data=""):
        return subprocess.run([exe, *args], cwd=tmp, input=data, capture_output=True,
                              text=True, check=True, env=env, timeout=20).stdout
    call("init")
    moon = root / ".bboxy/Moon.den"
    assert not (root / ".git").exists()
    assert not (root / ".agents").exists()
    assert "2 states" in call("check", moon)
    source = moon.read_text()
    config = json.loads((moon.parent / "den.mcp.json").read_text())
    assert Path(config["mcpServers"]["den"]["command"]).samefile(exe)
    moon.write_text("mine")
    call("init", "--skill")
    skill = root / ".agents/skills/den/SKILL.md"
    assert "den_render" in skill.read_text()
    skill.write_text("custom")
    call("init", "--skill")
    assert moon.read_text()=="mine" and skill.read_text()=="custom"
    requests = [("initialize",{}),("tools/list",{})]
    for name, text in [("den_check",source),("den_render",source),("den_check","broken")]:
        requests.append(("tools/call",dict(name=name, arguments={"source":text})))
    stream = "".join(json.dumps(dict(jsonrpc="2.0",id=i,method=m,params=p))+"\n"
                     for i,(m,p) in enumerate(requests))
    replies = [json.loads(line)["result"] for line in call("mcp", data=stream).splitlines()]
    assert replies[0]["serverInfo"]["name"] == "bboxy450-den"
    assert len(replies[1]["tools"])==2 and not replies[2]["isError"]
    assert "Moon" in replies[3]["content"][0]["text"] and replies[4]["isError"]
    print("offline init, skill, no overwrites, MCP check/render and rejection passed")
