// The launcher: remembered servers and the local library (Tauri commands in
// stl-desktop/src/main.rs). Library data never passes through here.
const invoke = window.__TAURI__.core.invoke;
const $ = (id) => document.getElementById(id);

function status(text, error = false) {
  const el = $("status");
  el.textContent = text;
  el.className = error ? "error" : "";
}

async function busy(button, label, work) {
  const old = button.textContent;
  button.disabled = true;
  button.textContent = label;
  try {
    await work();
  } catch (err) {
    status(String(err), true);
  } finally {
    button.disabled = false;
    button.textContent = old;
  }
}

let servers = [];

/** Plain http to another computer (loopback is fine). */
function unencrypted(address) {
  try {
    const u = new URL(address);
    const host = u.hostname.replace(/^\[|\]$/g, "");
    return u.protocol === "http:" && !(host === "localhost" || host === "::1" || /^127\./.test(host));
  } catch {
    return false;
  }
}

function render() {
  const list = $("servers");
  list.replaceChildren();
  if (!servers.length) {
    const li = document.createElement("li");
    li.className = "muted";
    li.textContent = "No servers yet.";
    list.append(li);
  }
  servers.forEach((s, i) => {
    const li = document.createElement("li");
    const name = document.createElement("span");
    name.className = "name";
    name.textContent = s.name || s.url;
    const url = document.createElement("span");
    url.className = "url";
    url.textContent = s.name ? s.url : "";
    if (unencrypted(s.url)) {
      const warn = document.createElement("span");
      warn.className = "warn";
      warn.textContent = "Not encrypted";
      warn.title = "Plain http to another computer: anyone on the network between can read the traffic and change the pages. Use https where you can.";
      url.append(" ", warn);
    }
    const go = document.createElement("button");
    go.textContent = "Connect";
    go.addEventListener("click", () => busy(go, "Connecting…", async () => {
      status(`Connecting to ${s.url}…`);
      await invoke("connect", { url: s.url });
    }));
    const remove = document.createElement("button");
    remove.className = "link";
    remove.textContent = "Remove";
    remove.addEventListener("click", async () => {
      servers = servers.filter((_, k) => k !== i);
      await invoke("save_servers", { servers });
      render();
    });
    li.append(name, url, go, remove);
    list.append(li);
  });
}

async function init() {
  // The shell copies the title to its window.
  document.title = `StlArchivist ${await window.__TAURI__.app.getVersion()}`;
  servers = await invoke("list_servers");
  render();
  const local = await invoke("local_state");
  $("data-dir").value = local.running || local.last || (await invoke("default_data_dir"));
  if (local.running) $("local-note").textContent = `A local server is running on ${local.running}.`;
  $("open-last").checked = local.open_last;
  $("local-accounts").checked = local.accounts;
  // The app's first launcher page opens the last library (not after Switch server…).
  const last = await invoke("startup_target");
  if (last?.kind === "local") {
    $("data-dir").value = last.data_dir;
    $("open-local").click();
  } else if (last?.kind === "server") {
    status(`Connecting to ${last.url}…`);
    await invoke("connect", { url: last.url });
  }
}

$("open-last").addEventListener("change", (e) => {
  invoke("set_open_last", { on: e.currentTarget.checked }).catch((err) => status(String(err), true));
});

$("local-accounts").addEventListener("change", (e) => {
  invoke("set_local_accounts", { on: e.currentTarget.checked }).catch((err) => status(String(err), true));
});

$("browse").addEventListener("click", async () => {
  const dir = await invoke("pick_folder");
  if (dir) $("data-dir").value = dir;
});

$("open-local").addEventListener("click", (e) => busy(e.currentTarget, "Starting…", async () => {
  status(`Starting the local library in ${$("data-dir").value}… (the first start of an older library backs it up and converts it, which can take several minutes)`);
  await invoke("start_local", { dataDir: $("data-dir").value });
}));

$("add").addEventListener("submit", (e) => {
  e.preventDefault();
  const button = e.currentTarget.querySelector("button");
  busy(button, "Connecting…", async () => {
    const url = $("url").value.trim();
    status(`Connecting to ${url}…`);
    const entry = { name: $("name").value.trim(), url };
    // The shell keeps one entry per address: this one replaces any other spelling of it.
    await invoke("save_servers", { servers: [...servers, entry] });
    servers = await invoke("list_servers");
    render();
    await invoke("connect", { url });
  });
});

init().catch((err) => status(String(err), true));
