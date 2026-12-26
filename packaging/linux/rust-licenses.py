"""Prints the licence texts of the Rust libraries inside the Linux programs."""
import json
import pathlib
import subprocess

meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform",
     subprocess.check_output(["rustc", "--print", "host-tuple"], text=True).strip()]))
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
queue = [p["id"] for p in meta["packages"] if p["name"] in ("highdive-cli", "highdive-ui")]
seen = set()
while queue:
    node = queue.pop()
    if node not in seen:
        seen.add(node)
        # Tools of the build and the tests are not in the programs.
        queue += [d["pkg"] for d in nodes[node]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
for package in sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"])):
    if package["source"] is None:
        continue
    print(f"{'=' * 80}\n{package['name']} {package['version']}: {package['license'] or 'see below'}\n{package['repository'] or ''}\n")
    for path in sorted(pathlib.Path(package["manifest_path"]).parent.iterdir()):
        if path.is_file() and path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE")):
            print(path.read_text(errors="replace").strip(), "\n")
