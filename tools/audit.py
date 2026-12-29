"""The release's audit gate: stop on a known vulnerability in the dependencies.

    python tools/audit.py              # cargo audit (rust/) and npm audit (web/)
    python tools/audit.py --self-test  # the parsing, on sample reports

Fails (exit 1) on any RustSec vulnerability in rust/Cargo.lock, on any high or critical npm
advisory in the web client's shipped packages (`--omit=dev`), and on any critical one in its
build tools (they run on the machine that builds the release), unless its id is in
`.github/audit-allowlist.txt`. Warnings (unmaintained or yanked crates, lower npm
severities) are only reported. The Release workflow runs this before anything is tagged;
`rust.yml`'s audit job keeps reporting everything on every run.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ALLOWLIST = ROOT / ".github" / "audit-allowlist.txt"
BLOCKING_NPM = {"high", "critical"}
BLOCKING_NPM_DEV = {"critical"}


def allowed_ids(text):
    """Advisory ids accepted after review: the first word of each line; # starts a comment."""
    ids = set()
    for line in text.splitlines():
        line = line.split("#", 1)[0].strip()
        if line:
            ids.add(line.split()[0])
    return ids


def cargo_findings(report):
    """(blocking, notes) from `cargo audit --json`: vulnerabilities block, warnings are notes."""
    blocking = []
    for v in report.get("vulnerabilities", {}).get("list", []):
        a, p = v.get("advisory", {}), v.get("package", {})
        blocking.append((a.get("id", "?"), f"{p.get('name')} {p.get('version')}: {a.get('title', '')}"))
    notes = []
    for kind, items in (report.get("warnings") or {}).items():
        for w in items or []:
            p, a = w.get("package", {}), w.get("advisory") or {}
            notes.append(f"{kind}: {p.get('name')} {p.get('version')} {a.get('id', '')}".rstrip())
    return blocking, notes


def npm_findings(report, block=BLOCKING_NPM):
    """(blocking, notes) from `npm audit --json`: advisories of the severities `block` block."""
    blocking, notes, seen = [], [], set()
    for name, vuln in (report.get("vulnerabilities") or {}).items():
        for via in vuln.get("via", []):
            if not isinstance(via, dict):
                continue  # through another package, listed itself
            url = via.get("url", "")
            m = re.search(r"(GHSA-[\w-]+)$", url)
            ident = m.group(1) if m else str(via.get("source", "?"))
            if (ident, name) in seen:
                continue
            seen.add((ident, name))
            line = f"{name}: {via.get('title', '')} ({via.get('severity')})"
            if via.get("severity") in block:
                blocking.append((ident, line))
            else:
                notes.append(f"{ident} {line}")
    return blocking, notes


def dev_findings(everything, shipped):
    """(blocking, notes) of the build tools: a report of all packages, less what `shipped` found."""
    known = {i for i, _ in shipped[0]} | {n.split()[0] for n in shipped[1]}
    blocking, notes = npm_findings(everything, BLOCKING_NPM_DEV)
    return [f for f in blocking if f[0] not in known], [n for n in notes if n.split()[0] not in known]


def judge(findings, allowed):
    """The blocking findings not on the allowlist."""
    return [(i, t) for i, t in findings if i not in allowed]


def run_json(cmd, cwd):
    # Both tools exit non-zero when they find something; their report is still JSON.
    out = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, shell=sys.platform == "win32")
    try:
        return json.loads(out.stdout)
    except json.JSONDecodeError:
        sys.exit(f"{' '.join(cmd)} gave no report:\n{out.stdout}\n{out.stderr}")


def main():
    allowed = allowed_ids(ALLOWLIST.read_text(encoding="utf-8")) if ALLOWLIST.exists() else set()
    cargo = cargo_findings(run_json(["cargo", "audit", "--json"], ROOT / "rust"))
    npm = npm_findings(run_json(["npm", "audit", "--omit=dev", "--json"], ROOT / "web"))
    dev = dev_findings(run_json(["npm", "audit", "--json"], ROOT / "web"), npm)
    failed = False
    for label, (blocking, notes) in (("Rust", cargo), ("npm", npm), ("npm, build tools", dev)):
        for n in notes:
            print(f"note ({label}): {n}")
        for i, t in blocking:
            mark = "allowed" if i in allowed else "BLOCKS THE RELEASE"
            print(f"{mark} ({label}): {i} {t}")
        failed |= bool(judge(blocking, allowed))
    unused = allowed - {i for i, _ in cargo[0] + npm[0] + dev[0]}
    for i in sorted(unused):
        print(f"note: {i} is on the allowlist but no longer found: take it off")
    if failed:
        sys.exit("A vulnerability blocks the release: update the dependency, or review it and add its id to .github/audit-allowlist.txt")
    print("No blocking vulnerability.")


def self_test():
    cargo = {
        "vulnerabilities": {"found": True, "list": [{"advisory": {"id": "RUSTSEC-2026-0001", "title": "bad"}, "package": {"name": "a", "version": "1.0.0"}}]},
        "warnings": {"unmaintained": [{"package": {"name": "b", "version": "2.0.0"}, "advisory": {"id": "RUSTSEC-2025-0002"}}]},
    }
    blocking, notes = cargo_findings(cargo)
    assert blocking == [("RUSTSEC-2026-0001", "a 1.0.0: bad")], blocking
    assert notes == ["unmaintained: b 2.0.0 RUSTSEC-2025-0002"], notes
    assert cargo_findings({"vulnerabilities": {"found": False, "list": []}, "warnings": {}}) == ([], [])

    npm = {"vulnerabilities": {
        "lib": {"severity": "high", "via": [{"source": 1, "title": "proto", "url": "https://github.com/advisories/GHSA-aaaa-bbbb-cccc", "severity": "high"}]},
        "user": {"severity": "high", "via": ["lib"]},
        "minor": {"severity": "moderate", "via": [{"source": 2, "title": "redos", "url": "https://github.com/advisories/GHSA-dddd-eeee-ffff", "severity": "moderate"}]},
    }}
    blocking, notes = npm_findings(npm)
    assert blocking == [("GHSA-aaaa-bbbb-cccc", "lib: proto (high)")], blocking
    assert notes == ["GHSA-dddd-eeee-ffff minor: redos (moderate)"], notes

    everything = {"vulnerabilities": {**npm["vulnerabilities"],
        "bundler": {"severity": "critical", "via": [{"source": 3, "title": "rce", "url": "https://github.com/advisories/GHSA-gggg-hhhh-iiii", "severity": "critical"}]},
        "parser": {"severity": "high", "via": [{"source": 4, "title": "dos", "url": "https://github.com/advisories/GHSA-jjjj-kkkk-llll", "severity": "high"}]},
    }}
    dev = dev_findings(everything, (blocking, notes))
    assert dev == ([("GHSA-gggg-hhhh-iiii", "bundler: rce (critical)")], ["GHSA-jjjj-kkkk-llll parser: dos (high)"]), dev

    allowed = allowed_ids("# reviewed\nGHSA-aaaa-bbbb-cccc  # not reachable: dev only (2026-12-26)\n\n")
    assert allowed == {"GHSA-aaaa-bbbb-cccc"}, allowed
    assert judge(blocking, allowed) == []
    assert judge(cargo_findings(cargo)[0], allowed) == [("RUSTSEC-2026-0001", "a 1.0.0: bad")]
    print("self-test ok")


if __name__ == "__main__":
    self_test() if "--self-test" in sys.argv else main()
