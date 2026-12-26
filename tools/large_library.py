"""A large synthetic library, and timings of what the Library page asks the server.

    python tools/large_library.py make DATA_DIR [--models 50000] [--images 4] [--seed 1]
    python tools/large_library.py measure DATA_DIR [--runs 5]

`make` lets stl-server create the data directory (its schema and an administrator,
large/large-password), then fills models.db directly: models with creators, tags,
scales, collections, sculptors, categories and releases from realistic pools, images
(without thumbnails), file lists. The archives do not exist: it is for the catalogue's
queries, not for crawls.

`measure` starts stl-server on the data directory, signs in and times, over several runs,
the requests the Library page makes: the id list (all, filtered, searched, sorted), a
block of rows, the filter tree with counts, the library statistics, a model's details,
and a mass edit of 5 000 models (tags added). It prints the median and the slowest of
each, and the targets they are judged by.

The stl-server program: rust/target/debug (or release, with --release-build), or STL_SERVER.
"""

from __future__ import annotations

import argparse
import http.cookiejar
import json
import os
import random
import socket
import sqlite3
import statistics
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
USER, PASSWORD = "large", "large-password"
HEADERS = {"X-Requested-With": "stl-web", "Content-Type": "application/json"}

# Targets on the server (milliseconds, the median of the runs).
TARGETS = {
    "ids: all": 300,
    "ids: filter": 300,
    "ids: search": 500,
    "ids: sort by title": 300,
    "rows: block of 100": 150,
    "filter tree with counts": 500,
    "filter tree, filtered": 500,
    "library statistics": 500,
    "model details": 100,
    "mass edit: 5000 models": 5000,
}


def server_program(release: bool) -> str:
    if os.environ.get("STL_SERVER"):
        return os.environ["STL_SERVER"]
    exe = "stl-server.exe" if os.name == "nt" else "stl-server"
    path = ROOT / "rust" / "target" / ("release" if release else "debug") / exe
    if not path.is_file():
        sys.exit(f"{path} not found: cd rust && cargo build -p stl-server" + (" --release" if release else ""))
    return str(path)


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class Server:
    """stl-server on `data`, stopped on exit."""

    def __init__(self, exe: str, data: Path):
        self.port = free_port()
        self.base = f"http://127.0.0.1:{self.port}"
        env = {**os.environ, "STL_LOG": "warn"}
        self.proc = subprocess.Popen([exe, "--data-dir", str(data), "--bind", f"127.0.0.1:{self.port}"], env=env)
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(self.jar))
        deadline = time.time() + 120
        while time.time() < deadline:
            if self.proc.poll() is not None:
                sys.exit(f"stl-server ended ({self.proc.returncode})")
            try:
                self.opener.open(self.base + "/api/auth/me", timeout=2)
            except urllib.error.HTTPError:
                return
            except OSError:
                time.sleep(0.3)
                continue
            return
        sys.exit("stl-server did not answer")

    def call(self, method: str, path: str, body=None):
        data = None if body is None else json.dumps(body).encode()
        req = urllib.request.Request(self.base + path, data=data, method=method, headers=HEADERS)
        try:
            with self.opener.open(req, timeout=600) as r:
                raw = r.read()
                return json.loads(raw) if raw and r.headers.get("content-type", "").startswith("application/json") else None
        except urllib.error.HTTPError as e:
            sys.exit(f"{method} {path}: {e.code} {e.read().decode(errors='replace')[:300]}")

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.proc.terminate()
        try:
            self.proc.wait(timeout=30)
        except subprocess.TimeoutExpired:
            self.proc.kill()


def words(rng: random.Random, n: int, prefix: str) -> list[str]:
    syllables = ["ka", "lo", "ri", "dan", "mor", "vel", "this", "gor", "ul", "eth", "ran", "sha", "kor", "mi", "zan"]
    out = set()
    while len(out) < n:
        out.add(prefix + "".join(rng.choice(syllables) for _ in range(rng.randint(2, 4))).capitalize())
    return sorted(out)


def make(args) -> None:
    exe = server_program(args.release_build)
    data = Path(args.data_dir)
    if (data / "models.db").exists():
        sys.exit(f"{data} has a library already")
    data.mkdir(parents=True, exist_ok=True)
    subprocess.run([exe, "create-admin", USER, "--data-dir", str(data)], env={**os.environ, "STL_ADMIN_PASSWORD": PASSWORD}, check=True,
                   stdout=subprocess.DEVNULL)
    with Server(exe, data):  # creates and migrates models.db
        pass
    rng = random.Random(args.seed)
    creators = words(rng, 1500, "")
    tags = [w.lower() for w in words(rng, 4000, "")]
    collections = words(rng, 300, "")
    sculptors = words(rng, 600, "")
    categories = ["Miniature", "Bust", "Terrain", "Vehicle", "Monster", "Hero", "Prop", "Base", "Diorama", "Statue"]
    releases = [f"{y}-{m:02d} {c}" for y in range(2019, 2027) for m in range(1, 13) for c in ("Release", "Bundle")]
    scales = ["28mm", "32mm", "35mm", "54mm", "75mm", "1/10", "1/12", "1/24"]
    sources = ["Patreon", "MyMiniFactory", "Cults3D", "Gumroad", "Kickstarter", "Printables", ""]
    db = sqlite3.connect(data / "models.db")
    db.execute("PRAGMA foreign_keys = ON")
    cur = db.cursor()
    root = str(data / "archives").replace("\\", "/")
    group = cur.execute("SELECT id FROM library_groups LIMIT 1").fetchone()
    if group is None:
        cur.execute("INSERT INTO library_groups (uuid, name) VALUES ('large-group', 'Large')")
        group = (cur.lastrowid,)
    cur.execute("INSERT INTO libraries (uuid, name, root, group_id) VALUES ('large', 'Large', ?, ?)", (root, group[0]))
    library = cur.lastrowid
    ids = {}
    for table, names in (("sculptors", sculptors), ("collections", collections), ("categories", categories), ("releases", releases),
                         ("tags", tags), ("scales", scales)):
        cur.executemany(f"INSERT INTO {table} (name) VALUES (?)", [(n,) for n in names])
        ids[table] = [r[0] for r in cur.execute(f"SELECT id FROM {table} ORDER BY id")]
    subs = []
    for col in ids["collections"]:
        for i in range(rng.randint(1, 5)):
            cur.execute("INSERT INTO subcollections (collection_id, name) VALUES (?, ?)", (col, f"Part {i + 1}"))
            subs.append((col, cur.lastrowid))
    sub_of: dict[int, list[int]] = {}
    for col, sub in subs:
        sub_of.setdefault(col, []).append(sub)
    now = "2026-12-01 10:00:00.000000"
    t0 = time.time()
    batch_models, batch_tags, batch_scales, batch_images, batch_files = [], [], [], [], []
    first = (cur.execute("SELECT coalesce(max(id), 0) FROM models").fetchone()[0]) + 1
    image_id = (cur.execute("SELECT coalesce(max(id), 0) FROM images").fetchone()[0]) + 1

    def flush():
        cur.executemany(
            "INSERT INTO models (id, title, creator, source, release_year, release_month, url, description, library_id, rel_path, "
            "rel_folder, archive_hash, archive_size, archive_mtime_ns, sequence, presupports, warning, is_missing, to_print, created_at, "
            "updated_at, sculptor_id, collection_id, subcollection_id, category_id, release_id, needs_check, printed_count, rating) "
            "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", batch_models)
        cur.executemany("INSERT OR IGNORE INTO model_tags (model_id, tag_id) VALUES (?, ?)", batch_tags)
        cur.executemany("INSERT OR IGNORE INTO model_scales (model_id, scale_id) VALUES (?, ?)", batch_scales)
        cur.executemany("INSERT INTO images (id, model_id, filename, dhash, position) VALUES (?, ?, ?, ?, ?)", batch_images)
        cur.executemany("INSERT INTO stl_files (model_id, filename, file_size) VALUES (?, ?, ?)", batch_files)
        for b in (batch_models, batch_tags, batch_scales, batch_images, batch_files):
            b.clear()

    for n in range(args.models):
        mid = first + n
        creator = rng.choice(creators)
        col = rng.choice(ids["collections"]) if rng.random() < 0.7 else None
        sub = rng.choice(sub_of[col]) if col and rng.random() < 0.6 else None
        year = rng.randint(2019, 2026)
        title = f"{rng.choice(tags).capitalize()} {rng.choice(tags)} {n}"
        folder = f"{creator}/{year}/{col or 'Misc'}"
        batch_models.append((
            mid, title, creator, rng.choice(sources) or None, year, rng.randint(1, 12), None,
            "A model." if rng.random() < 0.3 else None, library, f"{folder}/{title}.zip", folder, f"{mid:064x}",
            rng.randint(10_000, 900_000_000), 0, rng.randint(1, 40) if rng.random() < 0.4 else None,
            rng.choice(["No", "Presupported", "Lychee", None]), "No images" if rng.random() < 0.05 else None,
            1 if rng.random() < 0.02 else 0, now, now,
            rng.choice(ids["sculptors"]) if rng.random() < 0.5 else None, col, sub,
            rng.choice(ids["categories"]) if rng.random() < 0.8 else None,
            rng.choice(ids["releases"]) if rng.random() < 0.6 else None, 1 if rng.random() < 0.1 else 0, 0,
            rng.randint(1, 5) if rng.random() < 0.1 else None,
        ))
        for t in rng.sample(ids["tags"], rng.randint(2, 8)):
            batch_tags.append((mid, t))
        batch_scales.append((mid, rng.choice(ids["scales"])))
        for p in range(args.images):
            batch_images.append((image_id, mid, f"render{p}.jpg", "2:" + f"{rng.getrandbits(128):032x}", p))
            image_id += 1
        for f in range(rng.randint(1, 4)):
            batch_files.append((mid, f"part{f}.stl", rng.randint(1000, 50_000_000)))
        if len(batch_models) >= 5000:
            flush()
            print(f"  {n + 1} models...", end="\r", flush=True)
    flush()
    db.commit()
    db.execute("ANALYZE")
    db.close()
    print(f"{args.models} models, {args.models * args.images} images in {time.time() - t0:.0f} s: {data}")
    print(f"Sign in as {USER} / {PASSWORD}")


def measure(args) -> None:
    exe = server_program(args.release_build)
    data = Path(args.data_dir)
    with Server(exe, data) as s:
        s.call("POST", "/api/auth/login", {"name": USER, "password": PASSWORD})
        all_ids = s.call("POST", "/api/models/ids", {})["ids"]
        some_creator = s.call("POST", "/api/filter-tree", {"filter": {}, "show": ["author"], "counts": True})
        # The first creator of the facet (about 1 in 1500 models).
        author = (some_creator.get("creators") or [None])[0]
        flt = {"include": {"creator": [author]}} if author else {"has_value": ["creator"]}
        show = ["library", "author", "tags", "source", "date", "sculptor", "collection", "subcollection", "category", "release", "scale",
                "presupports", "path"]
        steps = {
            "ids: all": lambda: s.call("POST", "/api/models/ids", {}),
            "ids: filter": lambda: s.call("POST", "/api/models/ids", {"filter": flt}),
            "ids: search": lambda: s.call("POST", "/api/models/ids", {"search": "ka"}),
            "ids: sort by title": lambda: s.call("POST", "/api/models/ids", {"sort": {"column": "title", "descending": False}}),
            "rows: block of 100": lambda: s.call("POST", "/api/models/rows", {"ids": all_ids[1000:1100]}),
            "filter tree with counts": lambda: s.call("POST", "/api/filter-tree", {"filter": {}, "show": show, "counts": True}),
            "filter tree, filtered": lambda: s.call("POST", "/api/filter-tree", {"filter": flt, "show": show, "counts": True}),
            "library statistics": lambda: s.call("GET", "/api/stats/library"),
            "model details": lambda: s.call("GET", f"/api/models/{all_ids[len(all_ids) // 2]}"),
        }
        print(f"{len(all_ids)} models; filter: {json.dumps(flt)[:80]}")
        print(f"{'request':28} {'median ms':>10} {'slowest':>8} {'target':>7}")
        results = {}
        for name, step in steps.items():
            times = []
            for _ in range(args.runs):
                t = time.perf_counter()
                step()
                times.append((time.perf_counter() - t) * 1000)
            results[name] = times
        mass = all_ids[:5000]
        t = time.perf_counter()
        s.call("POST", "/api/models/mass-edit", {"ids": mass, "tags": "large-library-pass", "overwrite": False})
        results["mass edit: 5000 models"] = [(time.perf_counter() - t) * 1000]
        failed = 0
        for name, times in results.items():
            med, worst, target = statistics.median(times), max(times), TARGETS[name]
            mark = "" if med <= target else "  <-- over"
            failed += med > target
            print(f"{name:28} {med:10.0f} {worst:8.0f} {target:7}{mark}")
        sys.exit(1 if failed else 0)


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    m = sub.add_parser("make")
    m.add_argument("data_dir")
    m.add_argument("--models", type=int, default=50_000)
    m.add_argument("--images", type=int, default=4, help="images per model")
    m.add_argument("--seed", type=int, default=1)
    m.add_argument("--release-build", action="store_true")
    r = sub.add_parser("measure")
    r.add_argument("data_dir")
    r.add_argument("--runs", type=int, default=5)
    r.add_argument("--release-build", action="store_true")
    args = p.parse_args()
    (make if args.cmd == "make" else measure)(args)


if __name__ == "__main__":
    main()
