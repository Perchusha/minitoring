"""Collects the licence texts of everything Minitoring ships: assets/THIRD-PARTY.txt for Windows
and assets/THIRD-PARTY-SteamOS.txt for SteamOS.

Run it after changing dependencies: python tools/licenses.py
"""
import json
import pathlib
import subprocess

root = pathlib.Path(__file__).resolve().parent.parent


def text(package):
    folder = pathlib.Path(package["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")))
    # of "MIT OR Apache-2.0" we use MIT, so that is the text to include
    mit = [f for f in files if "MIT" in f.name.upper()]
    pick = mit if mit and "MIT" in (package["license"] or "") else files
    return "\n\n".join(f.read_text(encoding="utf-8", errors="replace").strip().replace("\r\n", "\n") for f in pick)


def collect(name, platform, programs, intro):
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", platform],
        cwd=root, capture_output=True, check=True).stdout)
    # metadata mixes the features of all platforms, the tree has only what is really built
    tree = subprocess.run(
        ["cargo", "tree", "--locked", "--target", platform, "--edges", "normal", "--prefix", "none", "--format", "{p}"]
        + [a for p in programs for a in ("--package", p)],
        cwd=root, capture_output=True, check=True, text=True).stdout
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    libraries = [p for p in meta["packages"] if (p["name"], "v" + p["version"]) in used and p["id"] not in meta["workspace_members"]]

    groups, missing = {}, []
    for p in sorted(libraries, key=lambda p: (p["name"], p["version"])):
        t = text(p)
        if not t:
            missing.append(p)
        groups.setdefault(t, []).append(p)

    out = ["Minitoring includes the following third-party work.\n\n" + intro.strip()
           + "\n\nThe Rust libraries below are under the terms that follow their names."]
    for t, ps in groups.items():
        names = "\n".join(f"{p['name']} {p['version']} ({p['license']}) {p['repository'] or ''}".rstrip() for p in ps)
        out.append("=" * 80 + "\n" + names + "\n" + "-" * 80 + "\n" + (t or "The package has no licence file of its own. Copyright (c) its authors; used under the MIT licence,\nwhose text is in Minitoring-MIT.txt."))
    (root / "assets" / name).write_text("\n\n".join(out) + "\n", encoding="utf-8", newline="\n")
    print(f"{name}: {len(libraries)} libraries, {len(groups)} different texts, {len(missing)} without a file: {', '.join(p['name'] for p in missing)}")


collect("THIRD-PARTY.txt", "x86_64-pc-windows-msvc", {"minitoring", "minitoring-settings"}, """
Noto Sans: SIL Open Font License 1.1, see NotoSans-OFL.txt
PawnIO.Modules 0.2.12 (AMDFamily17.bin and IntelMSR.bin, unmodified): GNU LGPL 2.1, see PawnIO.Modules-LGPL-2.1.txt
  source code: https://github.com/namazso/PawnIO.Modules/tree/0.2.12""")

protocol = (root / "crates" / "linux" / "protocol" / "gamescope-control.xml").read_text(encoding="utf-8")
terms = protocol.split("<copyright>")[1].split("</copyright>")[0]
collect("THIRD-PARTY-SteamOS.txt", "x86_64-unknown-linux-gnu", {"minitoring-linux", "minitoring-settings"}, """
Noto Sans: SIL Open Font License 1.1, see NotoSans-OFL.txt
The gamescope_control protocol, https://github.com/ValveSoftware/gamescope, under these terms:

""" + "\n".join(line.strip() for line in terms.strip().splitlines()))
