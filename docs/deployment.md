# Deploying StlArchivist

This guide is for whoever installs and runs StlArchivist: on one Windows PC, or as a server
that several people reach from their browsers or the desktop app. For using the program,
see the [user guide](user-guide.md).

- [How the pieces fit](#how-the-pieces-fit)
- [Option A: one Windows PC](#option-a-one-windows-pc)
- [Option B: a Linux server](#option-b-a-linux-server)
- [Option C: Docker](#option-c-docker)
- [Option D: a Windows server](#option-d-a-windows-server)
- [HTTPS and remote access](#https-and-remote-access)
- [Configuration reference](#configuration-reference)
- [Optional features](#optional-features)
- [Users and roles](#users-and-roles)
- [Moving an existing library](#moving-an-existing-library)
- [Backups, restore and upgrades](#backups-restore-and-upgrades)
- [Troubleshooting](#troubleshooting)

## How the pieces fit

| Piece | What it is |
|---|---|
| `stl-server` | The program that owns a library: database, thumbnails, crawls, jobs, users. Serves the web client and the API on one port (default `127.0.0.1:8770`). |
| Web client | The user interface, in `web/` beside the server (built from `web/` in the source). Any modern browser. |
| `stl-desktop` | The desktop app (Windows; Linux and macOS untested). Shows the web client in a window; can start a private server for a library on the same PC, or connect to a remote server. |
| Data directory | One folder per library: `models.db` (the model database), `thumbnails.lmdb/` (thumbnails), `settings.json` (library settings), `server.db` (user accounts), `server.json` (server settings), `backups/`, `removed/` (removed records kept 30 days for a restore). |

Archives stay where they are. The server reads them (and, when allowed, moves or deletes them)
at the paths it catalogued.

**One process per library.** A data directory can be open in only one server at a time (a
lock file, `library.lock`, enforces it). Stop one before starting another on the same library.

## Option A: one Windows PC

1. Run `StlArchivist_<version>_x64-setup.exe`. It installs for the current user; no
   administrator rights are needed.
2. Start **StlArchivist** from the Start menu.
3. Under **This computer**, keep or change the data directory (default
   `%LOCALAPPDATA%\stlLibrary`; pick an existing library's folder to open it) and click
   **Open**.
4. The first time, create the administrator account (name and a password of at least 8
   characters).

The program is installed in `%LOCALAPPDATA%\StlArchivist`; the default library folder is
`%LOCALAPPDATA%\stlLibrary` (the program's former name, kept so existing libraries open as
they are). Uninstalling removes only the program's own files, never the library, but you may
prefer a library folder of its own, on a drive with room for the
thumbnails.

The app starts its own server on a free local port and stops it when the window closes.
Nothing listens on the network. Jobs (crawls, maintenance) stop when the window closes; the
next crawl continues where it stopped.

To let other devices use the same library, run a server instead (options B–D) and connect
the desktop app to it under **Servers**.

## Option B: a Linux server

**The quickest way:** install the release's Debian package (amd64; Debian 12, Ubuntu 22.04 and
newer): `sudo apt install ./stlarchivist-server_<version>_amd64.deb`. It installs `stl-server`
and the web client, creates the `stlarchivist` user and starts the `stlarchivist` systemd
service on 127.0.0.1:8770, with its library in `/var/lib/stlarchivist`. Settings (`STL_BIND`,
`STL_UNRAR_PATH`, …) go in `/etc/default/stlarchivist`, then `sudo systemctl restart
stlarchivist`. Give the `stlarchivist` user read access to the archive folders (for example
with a group, or `setfacl -R -m u:stlarchivist:rX /srv/STL`). Removing the package keeps the
library. Only the service's user can enter `/var/lib/stlarchivist` (it holds API keys and
sessions): copy backups out with `sudo`. The service cannot write below `/usr`, `/boot` and
`/etc`, and has its own `/tmp`. The steps below build and install it by hand instead.

> The Linux build has not been tested yet. Report build or runtime errors.

### Build

Building needs Rust 1.93 or newer (rustup installs the current release) and Node.js 24. On
Debian or Ubuntu:

```bash
sudo apt update
sudo apt install -y build-essential pkg-config curl git
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source ~/.cargo/env
curl -fsSL https://deb.nodesource.com/setup_24.x | sudo -E bash -
sudo apt install -y nodejs

git clone <repository URL> stl_database
cd stl_database
./build.sh --server            # web client + rust/target/release/stl-server
```

### Install

```bash
sudo useradd --system --create-home --home-dir /var/lib/stllibrary stl
sudo mkdir -p /opt/stllibrary
sudo cp rust/target/release/stl-server /opt/stllibrary/
sudo cp -r web/dist /opt/stllibrary/web          # the server looks for web/ beside itself
```

`/var/lib/stllibrary/server.json`:

```json
{"bind": "127.0.0.1:8770", "roots": ["/srv/stl"]}
```

Use `"0.0.0.0:8770"` to listen on the network directly (only on a trusted LAN; see
[HTTPS](#https-and-remote-access)). `roots` are the folders editors may browse and crawl (with what is below them: a root of `/`
or of a drive such as `D:\`, or a library there, gives editors that whole disk).

`/etc/systemd/system/stllibrary.service`:

```ini
[Unit]
Description=StlArchivist server
After=network-online.target
Wants=network-online.target

[Service]
User=stl
Group=stl
ExecStart=/opt/stllibrary/stl-server --data-dir /var/lib/stllibrary
Restart=on-failure
# More detail in the journal: STL_LOG=debug
Environment=STL_LOG=info
NoNewPrivileges=yes
CapabilityBoundingSet=
ProtectSystem=full
PrivateTmp=yes

[Install]
WantedBy=multi-user.target
```

```bash
sudo chown -R stl: /var/lib/stllibrary
sudo chmod 700 /var/lib/stllibrary          # it holds API keys and sessions
sudo -u stl /opt/stllibrary/stl-server create-admin admin --data-dir /var/lib/stllibrary
sudo systemctl daemon-reload
sudo systemctl enable --now stllibrary
journalctl -u stllibrary -f        # the server's log
```

`create-admin` asks for the password (or reads `STL_ADMIN_PASSWORD`). It works only while the
library has no users yet; add more users in the web client afterwards.

**Permissions.** The `stl` user needs to read the archive folders. It also needs write
access to them for metadata sidecars (`METADATA.7z` per folder), *Sort files* and *Delete
files*. For a network share, mount it (for example with `cifs` and `uid=stl`) before the
service starts.

**RAR archives.** Stored (uncompressed) RAR members are read directly; compressed ones need
UnRAR: *Settings → Components* downloads it (RARLab's 7.23), or `sudo apt install unrar` (Debian *non-free*, Ubuntu *multiverse*).

## Option C: Docker

Every release is published on Docker Hub as `mankoc/stlarchivist:<version>` and
`mankoc/stlarchivist:latest` (development builds as `:nightly`) (linux/amd64): the server, its web client, pdfium (PDF previews)
and ONNX Runtime (AI embeddings). The container runs as uid 1000, listens on port 8770,
keeps everything it stores in `/data`, and reads the archives where you mount them.

### Install with Docker Compose

1. On the machine with the archives (Docker Engine with the Compose plugin), make a folder
   for StlArchivist and download the sample [`compose.yml`](../docker/compose.yml) into it:

   ```bash
   mkdir -p ~/stlarchivist && cd ~/stlarchivist
   curl -fsSLO https://raw.githubusercontent.com/mankoc/STL_archivist/main/docker/compose.yml
   mkdir -p data && sudo chown 1000:1000 data
   ```

2. Edit `compose.yml`: replace `/srv/STL` with the folder that holds your archives (mount
   more folders the same way). Keep the mount writable if you want `METADATA.7z` sidecars,
   *Sort files* or *Delete files*; with `:ro`, turn sidecars off in *Settings → Sidecars*.
3. Start it, and create the first administrator (it asks for a password):

   ```bash
   docker compose up -d
   docker compose exec stlarchivist stl-server create-admin admin
   ```

4. Open `http://<machine>:8770`, sign in, and in **Libraries** add `/library` (the path inside
   the container) and crawl it. Administrators can crawl any folder; for editors, list the
   folders they may use in `data/server.json` (`{"roots": ["/library"]}`) and run
   `docker compose restart`.
5. Optional: *Settings → Components* downloads UnRAR (for `.rar` archives) and the AI model
   files into `data/`.

**Updating:** `docker compose pull && docker compose up -d` (pin a version in `image:` to
update only when you choose to). **Backing up:** *Settings → Backups*, or copy the `data`
folder while the container is stopped.

**Moving an existing library into Docker:**

1. On the old server (or the desktop app), click *Settings → Backups & transfer → Export
   library*.
2. In the container's web client, click **Import library…** and upload that file.
3. Give each folder its path under `/library`. One rule does it for all: *Replace the path
   start* `D:\Minis` *with* `/library`.
4. **Check again**, type `REPLACE`, and import.

Records, edits, tags and thumbnails come along and nothing is re-read
([Moving an existing library](#moving-an-existing-library) has the other ways). Moved by
copying the archive folders with their `METADATA.7z` sidecars instead, a new library takes
the sidecars' records as they are and does not open the archives (see
[sidecars](user-guide.md)).

Without Compose, the same container:

```bash
docker run -d --name stlarchivist --restart unless-stopped \
  --cap-drop ALL --security-opt no-new-privileges:true \
  -p 8770:8770 -v "$PWD/data":/data -v /srv/STL:/library \
  mankoc/stlarchivist:latest
docker exec -it stlarchivist stl-server create-admin admin
```

To build the image yourself instead: `docker build -f docker/Dockerfile -t stlarchivist .` at
the root of the repository (then `STLARCHIVIST_IMAGE=stlarchivist docker compose up -d`).

`docker stop` (and `docker compose down` or an update) stops the server cleanly within a few
seconds: it stops the running job, cancels queued ones and writes the sidecars of the latest
edits. Versions up to 2026.45.41 ignored the signal, and Docker killed the server after ten
seconds.

**Health.** The image checks itself every 30 seconds (`docker ps` shows `healthy` or
`unhealthy`): `stl-server health` asks the server's `/api/auth/status` on the address in
`STL_BIND` and exits 0 or 1. The check allows two minutes for a large library to open; raise
`start_period` in `compose.yml` if yours takes longer. Outside Docker,
`stl-server health --url http://host:8770` checks any server (a monitor, a script).

**Publishing (maintainers).** `.github/workflows/docker.yml` builds the image; the Release
workflow pushes `<version>`, and `latest` once the release is published; the Nightly workflow
pushes `nightly` and `nightly-<commit>` (development builds, not for everyday use). It needs, under *Settings → Secrets and variables → Actions* of the
GitHub repository, the variable `DOCKERHUB_USERNAME`, the secret `DOCKERHUB_TOKEN` (a Docker
Hub access token with *Read & Write*), and optionally the variable `DOCKERHUB_IMAGE` (default
`<DOCKERHUB_USERNAME>/stlarchivist`). *Actions → Docker image → Run workflow* builds the image
without pushing it, to check it.

UnRAR is not included (it is not free software): download it in *Settings → Components* (it
lands in the data volume and is found by itself), or mount a copy and set `STL_UNRAR_PATH`.
The image's ONNX Runtime is the CPU build; for CLIP on an NVIDIA GPU, derive an image with
CUDA 12, cuDNN 9 and the Linux GPU build (NuGet's `Microsoft.ML.OnnxRuntime.Gpu.Linux`; `ORT_DYLIB_PATH` pointing at it),
and run it with `--gpus all` (NVIDIA Container Toolkit).

## Option D: a Windows server

Copy `stl-server.exe` and the `web` folder side by side (both are in the desktop app's
install folder, `%LOCALAPPDATA%\StlArchivist` by default, or in `rust\target\release` and
`web\dist` of a source build) and run:

```powershell
stl-server.exe --data-dir D:\STL_DB --bind 0.0.0.0:8770
```

To run it without anyone signed in, register it as a service with a service wrapper such as
[NSSM](https://nssm.cc) (`nssm install StlArchivist C:\StlArchivist\stl-server.exe --data-dir
D:\STL_DB`), or as a Task Scheduler task that starts at boot. Allow the port in Windows
Firewall. Run it under an account that can read (and, for sidecars, write) the archive
folders.

## HTTPS and remote access

The server speaks plain HTTP. On a trusted home network you can bind it to `0.0.0.0` and
open `http://<host>:8770/`. Anywhere else, keep it on `127.0.0.1` and put an HTTPS reverse
proxy in front. The proxy must pass WebSocket upgrades (live job progress uses
`/api/events`) and the original `Host` header, or the public name in `X-Forwarded-Host`: the
server refuses a WebSocket opened from a page of another origin, and compares the page's
origin with that name.

The server closes a connection whose client takes more than 30 seconds to send a request's
headers, or leaves it idle that long between requests. It sets no limit on how long a request
body or a download may take (backups and archives can be large): a server facing the internet
belongs behind a proxy, which can also limit those.

**Caddy** (automatic certificates):

```
stl.example.org {
    reverse_proxy 127.0.0.1:8770
}
```

**nginx:**

```nginx
server {
    listen 443 ssl;
    server_name stl.example.org;
    # ssl_certificate / ssl_certificate_key ...
    client_max_body_size 0;             # image uploads, library packages (import, sync)
    location / {
        proxy_pass http://127.0.0.1:8770;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;   # makes the session cookie HTTPS-only
        proxy_read_timeout 1h;
    }
}
```

**Security headers:** every response carries `X-Content-Type-Options: nosniff`,
`Referrer-Policy: same-origin`, `X-Frame-Options: DENY` and a `Content-Security-Policy` that
allows only the server's own scripts, styles, images and connections (plus WebAssembly for
the model viewer, `https://openrouter.ai` for the AI settings' model list, and the desktop
app's IPC) and forbids framing the app. A proxy should pass them on; one that adds its own
`Content-Security-Policy` must allow at least as much, or pages stop working.

**Caching and compression:** browsers keep the web client's scripts and styles (each build names
them by their content) and ask for the page itself every time, so a new version shows at the next
reload. The server compresses its answers for other computers; a browser on the server itself gets
them as they are, which is faster. A proxy has nothing to add to either.

**First-run setup is refused through a proxy** and from other machines: create the first
administrator on the server itself (in a browser on that machine, at `http://localhost:8770` or
`http://127.0.0.1:8770`, or with `stl-server create-admin`). Another name for the machine is
refused too, so that a web page whose name its owner points at this machine (DNS rebinding)
cannot create it.

**Failed sign-ins:** after five failed sign-ins from one address, the name is locked out at
that address for 15 minutes (an IPv6 address counts with its /64 network); from other
addresses its owner still signs in. Past five failures from anywhere, sign-ins of that name
are spaced out, up to 4 seconds apart, and one whose turn is more than 10 seconds away is
refused for the moment; an address where the name signed in during the last 30 days (since
the server started) skips this. Whatever the names, one address gets at most two password
checks at a time (the server runs four), so that made-up names from it cannot hold up everyone
else; a name that signed in there before does not wait for them. A wrong current password when changing one's own password
counts the same way.

**Behind a reverse proxy** every client arrives from the proxy's address, so they would all
share one lockout. List the proxy in `trusted_proxies` (`"trusted_proxies": ["127.0.0.1",
"::1"]` in `server.json` for one on the same machine; a range such as `172.16.0.0/12` for a
Docker network) and the client address it forwards counts instead (`X-Forwarded-For`, else
`Forwarded`, else `X-Real-IP`; Caddy and the nginx example above send the first). List only
your own proxies: from anywhere else a forwarded address is ignored, as anyone can write one.

## Configuration reference

Settings come from defaults, then `<data dir>/server.json`, then environment variables, then
the command line (later wins).

| `server.json` | Environment | Command line | Default | Purpose |
|---|---|---|---|---|
| | `STL_DATA_DIR` | `--data-dir` | platform default¹ | The library's data directory |
| `bind` | `STL_BIND` | `--bind` | `127.0.0.1:8770` | Address and port to listen on |
| `roots` | | | `[]` | Folders editors may browse and crawl; libraries count too; administrators may browse anywhere |
| `path_map` | | | `[]` | `[{"server": "/srv/stl", "client": "\\\\nas\\stl"}]`: how clients see server paths (*Copy path*, *Open folder*); clients on the server's own machine see paths as they are |
| `unrar` | `STL_UNRAR_PATH` | | the downloaded component, else `unrar` on `PATH` | UnRAR tool |
| `pdfium` | `STL_PDFIUM_PATH` | | beside the server, then the data directory | pdfium library |
| `onnxruntime` | `ORT_DYLIB_PATH` | | beside the server, then the data directory | ONNX Runtime library |
| `components_mirror` | | | official sources | base URL serving the component downloads by file name |
| `web_dir` | `STL_WEB_DIR` | | `web/` beside the server | The built web client |
| `ai` | `STL_AI_URL` (for `ai.url`) | | `<data dir>/ai` | AI tagger model server, see below |
| `compute` | `STL_COMPUTE` | | `local` | `workers`: CLIP and the AI tagger run only on compute workers, see below |
| `trusted_proxies` | `STL_TRUSTED_PROXIES` (comma-separated) | | none | Reverse proxies (addresses, or ranges such as `172.16.0.0/12`) whose forwarded client address counts for sign-in limits, see *HTTPS and remote access* |
| | `STL_LOG` | | `info` | Log detail (`error`, `warn`, `info`, `debug`) |
| | `STL_LOCAL_SECRET` | | none | Set by the desktop app for its local server: a one-time secret (32+ characters) that `/api/auth/local` trades, from the server's own machine only, for a session as the administrator `local`. Leave it unset |

¹ Windows `%LOCALAPPDATA%\stlLibrary`, Linux `$XDG_DATA_HOME/stlLibrary` (usually
`~/.local/share/stlLibrary`), macOS `~/Library/Application Support/stlLibrary`.

**Library settings** (`<data dir>/settings.json`) are separate and edited in the web client
(*Settings → Library*, administrators): thumbnails per archive and size, parallel workers,
crawler warnings and presupport patterns, STL file lists, metadata sidecars, AI embeddings,
file deletion and trash folder, file sorting. The file is the same one the earlier desktop
application used.

Other command-line commands:

```text
stl-server create-admin NAME [--data-dir DIR]     first administrator (no users yet)
stl-server restore FILE.7z [--data-dir DIR]        restore a backup (server stopped)
stl-server openapi                                 print the API description
stl-server libraries [list] | relocate FOLDER NEW_ROOT [--apply] [--fix-case] [--data-dir DIR]
                                                   list libraries and their folders, or move a folder
                                                   (checks first; server stopped)
stl-server worker --server URL [--data-dir DIR]    compute worker for a remote server (token in
                                                   STL_WORKER_TOKEN, from POST /api/workers/token:
                                                   it opens only the worker connection; the
                                                   desktop app starts it)
stl-server components status|install|remove [ID...] [--variant ID=V]... [--data-dir DIR]
                                                   the optional components of a folder, without
                                                   opening a library (JSON output)
```

The API is described at `/api/openapi.json` on a running server.

## Optional features

Each is enabled by making its files available; without them the rest works. On Windows x64
and Linux x64 the easiest way is *Settings → Components* (administrators),
which downloads pinned versions from their official sources into the data directory and
checks each file's SHA-256: llama.cpp build b9789 (`ai/bin/`; CPU, or CUDA 12.4 with its
runtime on Windows — Linux gets the CPU build), the AI tagger's model (`ai/models/`: Qwen3-VL 4B
by default or Qwen2.5-VL 3B; both can be installed, and choosing an installed one only switches to
it, recorded in `ai/models/selected.txt`), the CLIP
encoder (`models/clip_image_encoder.onnx`, exported from `openai/clip-vit-base-patch32` by
Xenova/clip-vit-base-patch32), ONNX Runtime 1.22.0 (the data directory; CPU, DirectML on
Windows with DirectML 1.15.4 beside it, or CUDA on Linux) and pdfium 8230 (the data
directory). The page shows the GPUs found (Linux: the PCI display devices in sysfs; Windows:
an NVIDIA driver) and offers CUDA for an NVIDIA card and DirectML on Windows by default;
choosing another variant of an installed component replaces it (restart the server if ONNX
Runtime was already loaded). The server needs outbound HTTPS to github.com, huggingface.co
and api.nuget.org (DirectML) for this; set
`"components_mirror": "https://mirror.example/stl/"` in `server.json` to fetch the same file
names from your own mirror instead. Components the configuration points elsewhere are left
alone. Installing manually works as described below.

**PDF previews** (thumbnails of PDFs inside archives): pdfium from
[pdfium-binaries](https://github.com/bblanchon/pdfium-binaries) (build 8230): `pdfium.dll`,
`libpdfium.so` or `libpdfium.dylib`, beside the server, in the data directory, or set
`"pdfium"`. PDFs come from downloaded archives, so pdfium never runs inside the server: each
PDF is rendered by a helper process (`stl-server pdf-thumb`, at most four at once) that limits
its own memory to 1 GB and is stopped after 30 seconds; a PDF that crashes or hangs it just
gets no thumbnail.

**AVIF pictures** are decoded the same way, by a helper process (`stl-server avif-decode`,
1 GB, 30 seconds): the AV1 decoder ends its whole process on some damaged pictures, so a bad
picture in an archive costs only its thumbnail. Nothing to install.

**AI image embeddings** (*Find by Image* and *Duplicates* by AI similarity): ONNX Runtime
1.17 or newer (`onnxruntime.dll` / `libonnxruntime.so`, set `"onnxruntime"` if it is not
beside the server) and the CLIP image encoder at `<data dir>/models/clip_image_encoder.onnx`
(or `STLLIBRARY_CLIP_MODEL`). The encoder is the ONNX export of
`openai/clip-vit-base-patch32`'s vision model, the same file the earlier desktop app used:

```bash
mkdir -p <data dir>/models
curl -L -o <data dir>/models/clip_image_encoder.onnx \
  https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/d15189d7028b43f1d3e65039190477f6af591c2a/onnx/vision_model.onnx
```

Then run *Settings → Maintenance → Compute missing embeddings* once; new crawls embed their thumbnails
when *compute embeddings during crawl* is on in the library settings.

The encoder runs on a GPU when the loaded ONNX Runtime supports one for the GPUs found, and
falls back to the CPU otherwise (the log says `CLIP encoder runs on …`, and the components
card shows it once the encoder is loaded):

| Platform | GPU | ONNX Runtime build | Also needs |
|---|---|---|---|
| Windows | any DirectX 12 GPU | DirectML (`Microsoft.ML.OnnxRuntime.DirectML`) | `DirectML.dll` 1.15+ beside `onnxruntime.dll` |
| Linux | NVIDIA | NuGet `Microsoft.ML.OnnxRuntime.Gpu.Linux` (its `libonnxruntime_providers_*.so` beside it) | CUDA 12 and cuDNN 9 on the library path |
| Linux | AMD | a MIGraphX or ROCm build (AMD's packages) | ROCm |
| Linux | Intel | an OpenVINO build (Intel's packages) | OpenVINO, the GPU driver |

Only the first two are downloaded by the server; point `"onnxruntime"` at a vendor build for
the others. On a GPU, embeddings are several times faster (an RTX 3070 with DirectML: about
2 ms per image, against 18 ms on the CPU) and give the same vectors.

**AI tagger:** llama.cpp's `llama-server`
([releases](https://github.com/ggml-org/llama.cpp/releases): a CPU build, or CUDA for an
NVIDIA GPU) and the two model files from
[Qwen/Qwen3-VL-4B-Instruct-GGUF](https://huggingface.co/Qwen/Qwen3-VL-4B-Instruct-GGUF):
`Qwen3VL-4B-Instruct-Q4_K_M.gguf` and `mmproj-Qwen3VL-4B-Instruct-F16.gguf` (about 3.3 GB,
Apache-2.0), or the older
[ggml-org/Qwen2.5-VL-3B-Instruct-GGUF](https://huggingface.co/ggml-org/Qwen2.5-VL-3B-Instruct-GGUF)
pair (Qwen Research License). Any other vision GGUF llama.cpp supports works through
`ai.model` / `ai.mmproj`. Either use the layout the earlier desktop app's AI setup created —
`<data dir>/ai/bin/llama-server[.exe]` and `<data dir>/ai/models/` (a `variant.txt` with
`cuda` in `bin/` offloads to the GPU) — or point the server at them:

```json
{"ai": {"llama_server": "/opt/llama/llama-server",
        "model": "/opt/llama/models/Qwen3VL-4B-Instruct-Q4_K_M.gguf",
        "mmproj": "/opt/llama/models/mmproj-Qwen3VL-4B-Instruct-F16.gguf",
        "gpu_layers": 99}}
```

The server starts `llama-server` on the first request (loading takes from seconds on a GPU
to a minute or two on a CPU), and stops it after ten idle minutes or when it stops. It listens on a free loopback port with a
new random API key for each start (`LLAMA_API_KEY`) and without its web page, so other programs
on the machine cannot use it; a `llama_server` set in `server.json` must accept both
(`--api-key`, `--no-webui`: llama.cpp builds since 2025 do). To use a
model server that is already running (any OpenAI-compatible endpoint with vision), set
`{"ai": {"url": "http://127.0.0.1:8080"}}` instead.

### Compute workers: AI on another machine

A server on a small machine (a NAS, a mini PC without a GPU) can hand CLIP embeddings and the
AI tagger to a computer that has one. On that computer, open the server in the desktop app,
go to *Settings → Workers* and turn on **Use this computer for AI** (editors).
The desktop app then runs `stl-server worker`, which connects to the server (out from the
computer, over the same address and a WebSocket like the event stream, so it works behind
NAT and through the reverse proxy), and does the work with the components in a folder of
that computer. Under *This computer* the card lists them and downloads them — the same
choices as the server's *Settings → Components* (DirectML for CLIP on Windows, the CUDA AI
runtime for an NVIDIA card; the defaults follow the GPUs found) — and *Change folder…* picks
where they go (by default the local library's folder, if the app has opened one, else
`%LOCALAPPDATA%\stlLibrary\worker`). The worker pauses while components are installed and
starts again with them. The switch is remembered: the worker starts again whenever the app
connects to that server, and stops when the app closes. The card lists the connected
workers, what each does, and how many requests it answered.

Jobs, progress, the review of suggestions and the database stay on the server; only images
and prompts travel to the worker, and vectors and replies come back. A worker's CLIP encoder
is used only when it is the same model as the library's (the downloaded encoder, or the
server's own file, by SHA-256): vectors of another model would not match.

The worker does not trust what a server sends it: it decodes each image itself (with the same
decoders and limits as crawls) and gives its model only its own JPEG of it, at most 2048 pixels a
side, leaving out anything that is not an image it can decode; and it answers with at most 1024
tokens. Its model server, llama.cpp, never decodes an image as a server sent it.

With a worker connected, the server always uses it. Without one, it depends on `compute`:

- `local` (default): the server's own ONNX Runtime and `llama-server`, when it has them.
- `workers` (`"compute": "workers"` in `server.json`, or `STL_COMPUTE=workers` for Docker):
  the server never runs the models itself. *Compute embeddings* and the AI tagger wait for a
  worker (and finish when one connects), crawls skip embeddings (compute them later), and
  *Find by Image* by AI similarity asks for a worker.

The worker's session is a new session of the user who turned it on, stored by the desktop
app in the system's credential store (Windows' Credential Manager, the macOS keychain; on Linux
in `servers.json` in its configuration folder); disabling that user, or turning the switch
off, ends it. Behind a reverse proxy, WebSocket upgrades must be passed on (they already are
for the event stream).

## Monitored folders

*Libraries*: the eye button (editors) monitors a library's folder. Every
*Check monitored folders every* minutes (*Settings → Library*, default 30) the server lists
the folder's archives and compares them with the library by size and modification date —
no archive is opened, so a check of an unchanged folder is cheap even on a NAS. When an
archive is new, changed or gone, it queues a crawl of the folder (shown in *Jobs* from the
user `monitor`; nothing is queued when nothing changed, or while a crawl of the folder or
*Update all* is waiting or running). The crawl adds and updates records as any crawl does;
records of archives that vanished are **marked missing** rather than deleted (an archive
that turns up in another library is matched by hash), and *Settings → Maintenance → Remove
missing archives* deletes the records of every missing archive. An archive that comes back
clears its mark at the next check. A monitored folder with no archives left is taken for an
unmounted share and not crawled; a manual crawl of it marks its records missing and deletes
nothing. Checks run while the server
does; changes made while it was off are found at the first check after it starts. Changes
are picked up at the next check, not at once, which also works on network shares where file
notifications do not.

## Users and roles

| Role | Can |
|---|---|
| **viewer** | Browse, search, filter, download archives, Find by Image, Statistics, read job progress |
| **editor** | Also: edit models and lookups, add and remove images, crawl folders (within the roots), run maintenance and duplicate searches, AI tagging, sidecars, rescan, sort and delete files (when enabled in the library settings) |
| **admin** | Also: manage users, change library settings, browse all folders, back up, compact the database, delete all records |

Administrators add users in *Settings → Users* (name, password, role), change roles, reset
passwords, disable and delete accounts. Everyone can change their own password from the
user menu. Accounts live in `<data dir>/server.db`, apart from the library.

## Moving an existing library

The data directory is the whole library: copy it (with the server stopped), or use a backup.
Records store their archive paths relative to their **library folder** (a library is a name
and one or more folders, each with a root and a permanent id), in a form that is the same on
every operating system; the only machine-specific part is each folder's root.

**Export and import** (both servers running, no command line): *Settings → Backups &
transfer*.

- *Export library* on the old server downloads a package (a backup).
- *Import library…* on the new one uploads it, or takes a backup already in its
  `backups/` folder. It lists the package's folders and checks each at the root you give
  it: by hand, *Browse…*, or one rule for all (*replace the path start* `D:\Minis` with
  `/library`).
- Typing `REPLACE` then replaces the new server's library while it runs. That library is
  backed up first (`…_pre_import.7z`), and user accounts (`server.db`) and its trash
  folder setting stay.
- A package whose records point outside their library folders, or at anything but an
  archive (a damaged or crafted one, or a sync from a server that is not what it should
  be), is refused before anything changes. A record like that already in a library names no file: downloads, the viewer
  and file operations skip it.
- The import needs free space for the unpacked package beside the data directory
  (`import/`, removed afterwards). The steps below do the same by hand.

**Sync** (*Settings → Backups & transfer → Sync with other servers*) keeps two servers
alike: a desktop app's local library and a NAS, say.

- The server where you click starts every request: the other one must be reachable from
  it, not the other way round.
- **Signing in.** It signs in to the other server once as one of its administrators and
  keeps only the session (in `server.db`; it lasts while it is used at least every 30
  days).
- **Folder rules** pair the two sides' folders (`D:\Minis` ⇄ `/library`).
- **Pull** replaces this library with the other's; **Push** replaces the other's with this
  one. The receiving side backs up first unless the remote's rules say not to, and keeps
  its 3 newest `…_pre_import.7z`.
- **What travels:** the settings, only the thumbnail images the receiving side lacks, and
  the database: after a first sync only the rows that changed (both sides compare row
  fingerprints in blocks of 128 rows), the whole database the first time, when the two
  databases' layouts differ, or when more than a third of the rows changed. Nothing is
  re-read. Backing the receiving side up first is a choice made for each sync.
- **Versions:** the receiving side must run the same version as the sending side, or a
  newer one.
- **Reverse proxies:** a push uploads the package to the other server, so a reverse
  proxy in front of it needs no body limit (`client_max_body_size 0` in nginx) and long
  timeouts.

**Same paths** (same machine, or the archives at the same paths): start the server on the
copied data directory. Done.

**Different paths** (another drive or mount point, a Linux server for a library catalogued on
Windows): start the server on the copied or restored data directory; the *Libraries* page shows
each folder that is not there as *root not found*. Click **Move** on each, choose the
folder where its archives now are, **Check** (every archive is looked up; found, missing and
found-with-another-letter-case are counted) and **Move**. Nothing is re-read: records, edits,
tags, thumbnails and embeddings stay. Moving from Windows to Linux, keep *adopt the letter
case found on disk* on, since Linux tells `Dragon.zip` and `dragon.zip` apart. On a headless
server:

```bash
stl-server libraries list --data-dir /srv/stl-data                                 # folders: id, name, root
stl-server libraries relocate "STL" /library/STL --data-dir /srv/stl-data            # check
stl-server libraries relocate "STL" /library/STL --apply --fix-case --data-dir /srv/stl-data
```

(with the server stopped: the command opens the library itself).

**From a version before libraries** (before 2026.43.7, or the PyQt desktop application): the
first start converts the library once — each crawled folder becomes a library, archives
outside every crawled folder get a library of their own (marked *made by the move to
libraries*), records of an archive catalogued twice under two spellings of its folder are
merged into one, and the database is rebuilt with relative paths. A backup is written first
(`backups/stlLibrary_backup_<time>_pre_libraries.7z`); the server refuses to convert without
it. The earlier versions cannot open the converted library.

**Without the database** (only the archives): crawl them. Folders with `METADATA.7z`
sidecars restore their records (titles, tags, lookups, thumbnails) from them instead of
starting from scratch.

## Backups, restore and upgrades

**Backups.** Administrators click *Settings → Backups → Back up now*. The server writes
`<data dir>/backups/stlLibrary_backup_<UTC time>.7z` with the database, the thumbnails and the
library settings, taken consistently while the server runs. Download backups from the same
card and keep copies elsewhere; delete old ones there too. User accounts (`server.db`) and
`server.json` are not in the backup: copy them yourself if needed. While a backup is
being written, the folder needs room for it and for a copy of the database beside it.

**Restore.** Stop the server (and close the desktop app if it has the library open), then:

```bash
stl-server restore /path/to/stlLibrary_backup_<time>.7z --data-dir /var/lib/stllibrary
```

The files it replaces are moved to `pre-restore-<time>` in the data directory. Backups from
the earlier desktop application's *Backup / Restore* work too. While the server runs,
*Settings → Backups & transfer → Import library…* does the same from the web client (with
each folder mapped to its place, see [Moving an existing library](#moving-an-existing-library)).

**Upgrades.** Stop the server, replace `stl-server` and the `web` folder (or run the new
installer), start it again. The database is upgraded automatically on start; make a backup
first.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| "the library is open in another process: …" | Another server, the desktop app, or `restore` has the library open. Stop it. The message names the process. |
| Setup screen says it must run on the server | First-run setup is accepted only from the server's own machine, at `localhost` or `127.0.0.1`, and not through a proxy. Use a browser on that machine at `http://localhost:<port>`, or `stl-server create-admin`. |
| The page loads but jobs never show progress | The proxy drops WebSocket upgrades on `/api/events`, or replaces the `Host` header without sending `X-Forwarded-Host` (the server then refuses the socket with 403); see the nginx example. |
| "outside the library's folders" when adding a folder | Editors can only browse `roots` and libraries. Add the folder to `roots` in `server.json` (and restart), or let an administrator add it. On Windows, name a network share as the root does (`\\nas\models`, not its mapped drive or the other way round). |
| `.rar` archives have no thumbnails (*images not read* in the crawl's log) | UnRAR is missing; download it in *Settings → Components*, install it, or set `unrar`, then *Generate thumbnails*. Their file lists are read without it. |
| No AI options | ONNX Runtime or the CLIP model is missing (embeddings), or `llama-server` / the model files are (tagger). *AI tagger* shows the reason. |
| Some archives are skipped or have no images | The built-in readers refuse a few unusual archives (the crawl log warns "cannot read archive"; each crawl tries them again), and CMYK JPEG and tiled ("grid") AVIF images are not decoded. |
| Thumbnails missing after moving the server | The `thumbnails.lmdb` folder was not copied with the database. |
