//! CLIP embeddings (ONNX Runtime) and PDF previews (pdfium). Both libraries are
//! loaded at runtime, so the server runs without them: a missing library or
//! model just turns the feature off.
//!
//! - ONNX Runtime: `onnxruntime` in `server.json`, `ORT_DYLIB_PATH`, or
//!   `onnxruntime.dll` / `libonnxruntime.so` / `.dylib` next to the server or in
//!   the data directory. The CLIP model is found as `image_embedding.model_path`
//!   does: `STLLIBRARY_CLIP_MODEL`, then `<data_dir>/models/clip_image_encoder.onnx`.
//!   The encoder runs on a GPU when the loaded ONNX Runtime build supports one
//!   for the GPUs found ([`gpu_providers`]: DirectML on Windows; CUDA, MIGraphX,
//!   ROCm or OpenVINO on Linux), else on the CPU.
//! - pdfium: `pdfium` in `server.json`, `STL_PDFIUM_PATH`, or the platform's
//!   pdfium library next to the server or in the data directory. It runs in a helper
//!   process (`stl-server pdf-thumb`, [`pdf_thumb_cli`]), never in the server: PDFs come
//!   from downloaded archives, and pdfium is C++ without Chromium's sandbox around it. The
//!   helper limits its own memory and is killed when it takes too long.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use ort::ep::{self, ExecutionProviderDispatch};
use ort::session::Session;
use ort::value::Tensor;
use pdfium_render::prelude::{PdfRenderConfig, Pdfium};

use crate::config::Config;

const MODEL_FILENAME: &str = "clip_image_encoder.onnx";
/// Images per inference call (`ai_embeddings_batch_size`'s default).
pub const BATCH: usize = 32;

/// `name` in the server's directory or the data directory, whichever exists.
fn beside(config: &Config, name: &str) -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    [exe_dir, Some(config.data_dir.clone())].into_iter().flatten().map(|d| d.join(name)).find(|p| p.is_file())
}

fn lib_name(base: &str) -> String {
    format!("{}{base}{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX)
}

// ── CLIP ─────────────────────────────────────────────────────────────────────

/// The CLIP image encoder, on ONNX Runtime.
pub struct Embedder {
    session: Mutex<Session>,
    input: String,
    output: String,
    pub model: PathBuf,
    /// Where it runs: `CPU`, `DirectML`, `CUDA`, `MIGraphX`, `ROCm`, `OpenVINO`.
    pub provider: &'static str,
}

/// ONNX Runtime allows one environment per process; it is kept once loaded
/// (a failed load is retried, possibly with another configuration).
static ORT_ENV: OnceLock<ort::environment::Environment> = OnceLock::new();
static ORT_INIT: Mutex<()> = Mutex::new(());

fn ort_env(config: &Config) -> Result<&'static ort::environment::Environment, String> {
    let _guard = ORT_INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(env) = ORT_ENV.get() {
        return Ok(env);
    }
    let dylib = config
        .onnxruntime
        .clone()
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from))
        .or_else(|| beside(config, &lib_name("onnxruntime")))
        .ok_or("ONNX Runtime not found (set \"onnxruntime\" in server.json or ORT_DYLIB_PATH)")?;
    // ONNX Runtime loads DirectML.dll by name, which would find the older one
    // in System32: load the one installed beside it first.
    let directml = dylib.with_file_name("DirectML.dll");
    if cfg!(windows) && directml.is_file() {
        ort::util::preload_dylib(&directml).map_err(|e| format!("cannot load {}: {e}", directml.display()))?;
    }
    let env = ort::init_from(&dylib)
        .map_err(|e| format!("cannot load ONNX Runtime {}: {e}", dylib.display()))?
        .with_name("stlLibrary")
        .build()
        .map_err(|e| format!("ONNX Runtime: {e}"))?;
    Ok(ORT_ENV.get_or_init(|| env))
}

/// The GPU execution providers to try, best first, for the GPUs found. Each is
/// skipped when the ONNX Runtime build lacks it or it fails to start (no
/// driver, CUDA or ROCm libraries missing).
fn gpu_providers(gpus: &[&str]) -> Vec<(&'static str, ExecutionProviderDispatch)> {
    let mut eps = Vec::new();
    if cfg!(windows) {
        eps.push(("DirectML", ep::DirectML::default().build()));
        return eps;
    }
    for gpu in gpus {
        match *gpu {
            "nvidia" => eps.push(("CUDA", ep::CUDA::default().build())),
            "amd" => {
                eps.push(("MIGraphX", ep::MIGraphX::default().build()));
                eps.push(("ROCm", ep::ROCm::default().build()));
            }
            "intel" => eps.push(("OpenVINO", ep::OpenVINO::default().with_device_type("GPU").build())),
            _ => {}
        }
    }
    eps
}

fn session(env: &ort::environment::Environment, model: &Path, provider: Option<&ExecutionProviderDispatch>) -> Result<Session, String> {
    let mut b = Session::builder(env).map_err(|e| e.to_string())?;
    if let Some(p) = provider {
        if p.name() == "DmlExecutionProvider" {
            // DirectML supports neither memory patterns nor parallel execution.
            b = b.with_memory_pattern(false).map_err(|e| e.to_string())?;
        }
        p.register(&mut b).map_err(|e| e.to_string())?;
    }
    b.commit_from_file(model).map_err(|e| e.to_string())
}

/// The encoder's file, when there is one.
pub fn model_path(config: &Config) -> Option<PathBuf> {
    std::env::var_os("STLLIBRARY_CLIP_MODEL")
        .map(PathBuf::from)
        .into_iter()
        .chain([config.data_dir.join("models").join(MODEL_FILENAME)])
        .find(|p| p.is_file())
}

impl Embedder {
    /// Load the encoder, on the best processor that runs it.
    pub fn load(config: &Config) -> Result<Embedder, String> {
        let model = model_path(config).ok_or_else(|| {
            format!("CLIP model not found (place {MODEL_FILENAME} in <data dir>/models or set STLLIBRARY_CLIP_MODEL)")
        })?;
        let env = ort_env(config)?;
        let mut found = None;
        for (name, p) in gpu_providers(&crate::components::gpus()) {
            match session(env, &model, Some(&p)) {
                Ok(s) => {
                    found = Some((s, name));
                    break;
                }
                Err(e) => tracing::info!("CLIP on {name} unavailable: {e}"),
            }
        }
        let (session, provider) = match found {
            Some(f) => f,
            None => (session(env, &model, None).map_err(|e| format!("cannot load the CLIP model {}: {e}", model.display()))?, "CPU"),
        };
        tracing::info!("CLIP encoder runs on {provider}");
        let input = session.inputs().first().map(|o| o.name().to_string()).ok_or("the model has no input")?;
        let names: Vec<String> = session.outputs().iter().map(|o| o.name().to_string()).collect();
        // As image_embedding._get_session: prefer pooler_output (Xenova exports).
        let output = if names.iter().any(|n| n == "pooler_output") { "pooler_output".to_string() } else {
            names.first().cloned().ok_or("the model has no output")?
        };
        Ok(Embedder { session: Mutex::new(session), input, output, model, provider })
    }

    /// L2-normalised float32 vectors (as little-endian bytes) for images;
    /// `None` for an image that cannot be decoded or a failed batch.
    pub fn embed(&self, images: &[Vec<u8>]) -> Vec<Option<Vec<u8>>> {
        let mut out = vec![None; images.len()];
        for start in (0..images.len()).step_by(BATCH) {
            let end = (start + BATCH).min(images.len());
            // Decoding and resizing take longer than a GPU's inference: all cores on it.
            let prepared: Vec<_> = images[start..end].par_iter().map(|img| stl_core::clip::preprocess(img).ok()).collect();
            let mut idx = Vec::new();
            let mut data = Vec::new();
            for (i, t) in prepared.into_iter().enumerate() {
                if let Some(t) = t {
                    idx.push(start + i);
                    data.extend_from_slice(&t);
                }
            }
            if idx.is_empty() {
                continue;
            }
            match self.run(idx.len(), data) {
                Ok(vectors) => {
                    for (i, v) in idx.into_iter().zip(vectors) {
                        out[i] = Some(v);
                    }
                }
                Err(e) => tracing::warn!("CLIP batch failed: {e}"),
            }
        }
        out
    }

    fn run(&self, n: usize, data: Vec<f32>) -> Result<Vec<Vec<u8>>, String> {
        let edge = stl_core::clip::INPUT as usize;
        let tensor = Tensor::from_array(([n, 3, edge, edge], data)).map_err(|e| e.to_string())?;
        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let outputs = session.run(ort::inputs![self.input.as_str() => tensor]).map_err(|e| e.to_string())?;
        let (shape, values) = outputs[self.output.as_str()].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
        let dim = shape.last().copied().unwrap_or(0) as usize;
        if dim == 0 || values.len() != n * dim {
            return Err(format!("unexpected output shape {shape:?}"));
        }
        Ok(values
            .chunks(dim)
            .map(|v| {
                let mut v = v.to_vec();
                stl_core::clip::normalize(&mut v);
                v.iter().flat_map(|x| x.to_le_bytes()).collect()
            })
            .collect())
    }
}

// ── PDF ──────────────────────────────────────────────────────────────────────

/// How long the PDF helper may take for one file.
const PDF_TIMEOUT: Duration = Duration::from_secs(30);
/// The PDF helper's memory.
const PDF_MEMORY: u64 = 1 << 30;
/// Its answer, a thumbnail, at most.
const PDF_MAX_OUTPUT: usize = 64 << 20;
/// PDF helpers at once (crawl workers wait for a turn).
const PDF_PARALLEL: usize = 4;

/// PDF thumbnails, made by the helper process (`stl-server pdf-thumb`).
pub struct PdfRenderer {
    /// `stl-server`.
    exe: PathBuf,
    /// The pdfium library.
    library: PathBuf,
    /// Helpers running.
    running: Mutex<usize>,
    turn: Condvar,
}

impl PdfRenderer {
    /// Find pdfium and check that the helper can load it.
    pub fn load(config: &Config) -> Result<PdfRenderer, String> {
        let library = config
            .pdfium
            .clone()
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("STL_PDFIUM_PATH").map(PathBuf::from))
            .or_else(|| beside(config, &lib_name("pdfium")))
            .ok_or("pdfium not found (set \"pdfium\" in server.json or STL_PDFIUM_PATH)")?;
        let exe = helper_exe().ok_or("the stl-server program was not found for the PDF helper")?;
        let renderer = PdfRenderer { exe, library, running: Mutex::new(0), turn: Condvar::new() };
        run_limited(renderer.command(&["--check"]), &[], PDF_TIMEOUT, 0).map_err(|e| format!("cannot load pdfium {}: {e}", renderer.library.display()))?;
        Ok(renderer)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = helper(&self.exe, "pdf-thumb");
        cmd.arg("--pdfium").arg(&self.library).args(args);
        cmd
    }

    /// The first page at 2x zoom on white (as `pdf_first_page_to_image_bytes`),
    /// as a thumbnail no larger than `max_size`; none when the helper fails, crashes or
    /// takes too long.
    pub fn thumbnail(&self, pdf: &[u8], max_size: u32) -> Option<Vec<u8>> {
        let _turn = self.wait_turn();
        let max = max_size.to_string();
        match run_limited(self.command(&["--max-size", &max]), pdf, PDF_TIMEOUT, PDF_MAX_OUTPUT) {
            Ok(thumb) if !thumb.is_empty() => Some(thumb),
            Ok(_) => None,
            Err(e) => {
                tracing::debug!("no PDF thumbnail: {e}");
                None
            }
        }
    }

    fn wait_turn(&self) -> Turn<'_> {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        while *running >= PDF_PARALLEL {
            running = self.turn.wait(running).unwrap_or_else(|e| e.into_inner());
        }
        *running += 1;
        Turn(self)
    }
}

/// A helper's place among the [`PDF_PARALLEL`]: given back when dropped.
struct Turn<'a>(&'a PdfRenderer);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        *self.0.running.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        self.0.turn.notify_one();
    }
}

/// The `stl-server` program: this one, or (when this is a test of the crate) the one cargo
/// builds beside the tests.
fn helper_exe() -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?;
    let name = format!("stl-server{}", std::env::consts::EXE_SUFFIX);
    if me.file_name().is_some_and(|n| n == name.as_str()) {
        return Some(me);
    }
    let up = me.parent()?.parent()?.join(&name);
    up.is_file().then_some(up)
}

/// `stl-server TASK`, run from the program at `exe` as a helper: without a console, because
/// it only uses its pipes and starts no other program.
fn helper(exe: &Path, task: &str) -> Command {
    let mut cmd = Command::new(exe);
    cmd.arg(task);
    stl_proc::no_console(&mut cmd);
    cmd
}

/// Run `cmd` with `input` on its standard input: its standard output, when it ends well
/// within `timeout` (else it is killed) with at most `max_output` bytes.
fn run_limited(mut cmd: Command, input: &[u8], timeout: Duration, max_output: usize) -> Result<Vec<u8>, String> {
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("cannot start the helper: {e}"))?;
    stl_proc::end_with_parent(&child);
    let (mut stdin, stdout) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
    let input = input.to_vec();
    // Writing and reading beside the wait: either pipe can fill up.
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&input); // a helper that stops reading ends the write
    });
    let (done, answered) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.take(max_output as u64 + 1).read_to_end(&mut out);
        let _ = done.send(());
        out
    });
    let start = Instant::now();
    // Its output ends when it does: until then there is no end to look for.
    let _ = answered.recv_timeout(timeout);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(1)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let _ = writer.join();
    let out = reader.join().unwrap_or_default();
    match status {
        None => Err(format!("the helper took longer than {}s and was stopped", timeout.as_secs())),
        Some(s) if !s.success() => Err(format!("the helper failed ({s})")),
        Some(_) if out.len() > max_output => Err("the helper's answer is too large".to_string()),
        Some(_) => Ok(out),
    }
}

/// `stl-server pdf-thumb --pdfium LIBRARY [--max-size N] [--check]`: a PDF on standard input,
/// its first page as a thumbnail on standard output (nothing when it has none). `--check`
/// only loads pdfium. Started by [`PdfRenderer`]; prints nothing else.
pub fn pdf_thumb_cli(args: &[String]) -> Result<(), String> {
    let mut library = None;
    let mut max_size = 512u32;
    let mut check = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--pdfium" => library = it.next().map(PathBuf::from),
            "--max-size" => max_size = it.next().and_then(|n| n.parse().ok()).filter(|n| (1..=10_000).contains(n)).ok_or("--max-size is 1 to 10000")?,
            "--check" => check = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let library = library.ok_or("--pdfium is needed")?;
    // Before pdfium is loaded or reads anything: a PDF that makes it run wild stops here.
    if !stl_proc::limit_memory(PDF_MEMORY) {
        return Err("cannot limit the helper's memory".to_string());
    }
    let bindings = Pdfium::bind_to_library(&library).map_err(|e| format!("cannot load pdfium {}: {e}", library.display()))?;
    let pdfium = Pdfium::new(bindings);
    if check {
        return Ok(());
    }
    let mut pdf = Vec::new();
    std::io::stdin().take(PDF_MEMORY).read_to_end(&mut pdf).map_err(|e| e.to_string())?;
    let thumb = first_page(&pdfium, &pdf).and_then(|png| stl_core::thumbnail::make_thumbnail(&png, max_size, false).ok()).unwrap_or_default();
    let mut out = std::io::stdout().lock();
    out.write_all(&thumb).and_then(|_| out.flush()).map_err(|e| e.to_string())
}

/// The most memory an AVIF helper may use.
const AVIF_MEMORY: u64 = 1 << 30;
/// The largest AVIF picture a helper is given, and the largest answer (8000 x 8000 RGB).
const AVIF_MAX_INPUT: u64 = 64 << 20;
const AVIF_MAX_OUTPUT: usize = 8 + 8000 * 8000 * 3;
const AVIF_TIMEOUT: Duration = Duration::from_secs(30);
/// The helper's exit code for a picture it could not decode (an abort is another).
const AVIF_DAMAGED: i32 = 2;

/// Decode every AVIF picture in a helper process (`stl-server avif-decode`): `rav1d` aborts
/// its process on some damaged pictures, and archives and web pages bring any picture.
/// Without the helper program AVIF pictures are refused.
pub fn isolate_avif() {
    stl_core::avif::decode_with(avif_in_helper);
}

fn avif_in_helper(data: &[u8]) -> Result<(u32, u32, Vec<u8>), stl_core::avif::Error> {
    use stl_core::avif::Error;
    let exe = helper_exe().ok_or_else(|| Error::Unsupported("the stl-server program was not found for the AVIF helper".into()))?;
    if data.len() as u64 > AVIF_MAX_INPUT {
        return Err(Error::Unsupported(format!("AVIF pictures over {} MB", AVIF_MAX_INPUT >> 20)));
    }
    let out = run_limited(helper(&exe, "avif-decode"), data, AVIF_TIMEOUT, AVIF_MAX_OUTPUT).map_err(|e| Error::Decode(format!("not decoded: {e}")))?;
    if out.len() < 8 {
        return Err(Error::Decode("not decoded".into()));
    }
    let w = u32::from_le_bytes(out[0..4].try_into().expect("4 bytes"));
    let h = u32::from_le_bytes(out[4..8].try_into().expect("4 bytes"));
    if (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(3)) != Some(out.len() - 8) {
        return Err(Error::Decode("the helper's answer does not match its size".into()));
    }
    Ok((w, h, out[8..].to_vec()))
}

/// `stl-server avif-decode`: an AVIF picture on standard input; its width and height
/// (little-endian u32) and RGB bytes on standard output, or exit code 2 when it cannot be
/// decoded. Started by [`isolate_avif`]'s decoder; prints nothing else.
pub fn avif_decode_cli() -> i32 {
    if !stl_proc::limit_memory(AVIF_MEMORY) {
        return 1;
    }
    let mut data = Vec::new();
    if std::io::stdin().take(AVIF_MAX_INPUT).read_to_end(&mut data).is_err() {
        return 1;
    }
    // rav1d decodes on the calling thread and needs more stack than a main thread has
    // (1 MB on Windows).
    let decoded = std::thread::Builder::new().stack_size(64 << 20).spawn(move || stl_core::avif::decode_here(&data)).map(|t| t.join());
    let Ok(Ok(decoded)) = decoded else { return 1 };
    match decoded {
        Ok((w, h, rgb)) => {
            let mut out = std::io::stdout().lock();
            let written = out.write_all(&w.to_le_bytes()).and_then(|_| out.write_all(&h.to_le_bytes())).and_then(|_| out.write_all(&rgb)).and_then(|_| out.flush());
            if written.is_ok() { 0 } else { 1 }
        }
        Err(_) => AVIF_DAMAGED,
    }
}

/// The first page at 2x zoom on white, as a PNG.
fn first_page(pdfium: &Pdfium, pdf: &[u8]) -> Option<Vec<u8>> {
    let doc = pdfium.load_pdf_from_byte_slice(pdf, None).ok()?;
    let page = doc.pages().get(0).ok()?;
    let bitmap = page.render_with_config(&PdfRenderConfig::new().scale_page_by_factor(2.0)).ok()?;
    let img = bitmap.as_image().ok()?.into_rgb8();
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// How long a failed load is remembered before it is tried again.
const RETRY_AFTER: Duration = Duration::from_secs(300);

/// The tools, loaded on first use and kept once loaded. A failure is logged
/// once and tried again after [`RETRY_AFTER`], or at once after [`Tools::retry`]
/// (when components were just installed).
#[derive(Default)]
pub struct Tools {
    embedder: OnceLock<Embedder>,
    embedder_failed: Mutex<Option<Instant>>,
    pdf: OnceLock<PdfRenderer>,
    pdf_failed: Mutex<Option<Instant>>,
}

fn cached<'a, T>(cell: &'a OnceLock<T>, failed: &Mutex<Option<Instant>>, what: &str, load: impl FnOnce() -> Result<T, String>) -> Option<&'a T> {
    if let Some(v) = cell.get() {
        return Some(v);
    }
    let mut failed = failed.lock().unwrap_or_else(|e| e.into_inner());
    if failed.is_some_and(|t| t.elapsed() < RETRY_AFTER) {
        return None;
    }
    match load() {
        Ok(v) => {
            tracing::info!("{what} available");
            *failed = None;
            let _ = cell.set(v);
            cell.get()
        }
        Err(e) => {
            if failed.is_none() {
                tracing::info!("{what} unavailable: {e}");
            }
            *failed = Some(Instant::now());
            None
        }
    }
}

impl Tools {
    /// The CLIP encoder, loaded at its first use; `None` when it cannot be.
    pub fn embedder(&self, config: &Config) -> Option<&Embedder> {
        cached(&self.embedder, &self.embedder_failed, "CLIP embeddings", || Embedder::load(config))
    }

    /// Where the loaded CLIP encoder runs (`None`: not loaded yet).
    pub fn clip_provider(&self) -> Option<&'static str> {
        self.embedder.get().map(|e| e.provider)
    }

    /// ONNX Runtime is loaded in this process (a new one needs a restart).
    pub fn ort_loaded(&self) -> bool {
        ORT_ENV.get().is_some()
    }

    /// The PDF renderer, loaded at its first use; `None` when it cannot be.
    pub fn pdf(&self, config: &Config) -> Option<&PdfRenderer> {
        cached(&self.pdf, &self.pdf_failed, "PDF previews", || PdfRenderer::load(config))
    }

    /// Forget earlier failures: try loading again on next use.
    pub fn retry(&self) {
        *self.embedder_failed.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.pdf_failed.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[cfg(test)]
mod tests {
    use super::run_limited;
    use std::process::Command;
    use std::time::{Duration, Instant};

    /// `script` in the platform's shell.
    fn shell(script: &str) -> Command {
        if cfg!(windows) {
            let mut c = Command::new("powershell");
            c.args(["-NoProfile", "-NonInteractive", "-Command", script]);
            stl_proc::no_window(&mut c); // PowerShell needs a console, a hidden one here
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", script]);
            c
        }
    }

    const SECOND: Duration = Duration::from_secs(20);

    #[test]
    fn the_answer_comes_back_and_input_goes_in() {
        let echo = if cfg!(windows) { "[Console]::OpenStandardInput().CopyTo([Console]::OpenStandardOutput())" } else { "cat" };
        let input: Vec<u8> = (0..1_000_000u32).map(|i| (i % 251) as u8).collect();
        assert_eq!(run_limited(shell(echo), &input, SECOND, 2_000_000).unwrap(), input, "larger than a pipe's buffer");
    }

    #[test]
    fn a_crash_or_too_much_gives_nothing() {
        assert!(run_limited(shell("exit 3"), b"%PDF", SECOND, 100).unwrap_err().contains("failed"));
        let lots = if cfg!(windows) { "[Console]::Out.Write('x' * 5000)" } else { "head -c 5000 /dev/zero" };
        assert!(run_limited(shell(lots), b"", SECOND, 100).unwrap_err().contains("too large"));
    }

    #[test]
    fn a_hang_is_stopped() {
        let start = Instant::now();
        let e = run_limited(shell("Start-Sleep 30; sleep 30"), b"", Duration::from_secs(2), 100).unwrap_err();
        assert!(e.contains("stopped"), "{e}");
        assert!(start.elapsed() < Duration::from_secs(15), "{:?}", start.elapsed());
    }

    #[test]
    fn a_helper_that_reads_nothing_does_not_block_the_writer() {
        let input = vec![0u8; 8 << 20];
        assert_eq!(run_limited(shell("exit 0"), &input, SECOND, 100).unwrap(), Vec::<u8>::new());
    }
}
