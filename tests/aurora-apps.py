import json
from pathlib import Path
import runpy
import subprocess

script = Path(__file__).resolve().parents[1] / "iso/airootfs/usr/local/bin/aurora-apps"
module = runpy.run_path(str(script))
suggest = module["suggest"]
for selected in [["godot"], ["--overwrite"], ["$(touch /tmp/example)"], "blender", ["unknown"]]:
    response = json.dumps(dict(reply="test", selected=selected))
    suggest.__globals__["api"] = lambda *a, **kw: {"choices": [{"message": {"content": response}}]}
    try:
        result = suggest("fake", "Skip Blender", {"blender"})
    except ValueError:
        assert selected != ["godot"]
    else:
        assert selected == ["godot"] and result[1] == {"godot"}
for commands, expected, code in [("5\n6\n5\nsave\n", "godot", 0), ("2\nback\n", "", 1)]:
    result = subprocess.run([script], input=commands, capture_output=True, text=True)
    assert (result.stdout.strip(), result.returncode) == (expected, code)
