//! Optional components the server can download into the data directory: the AI
//! tagger's runtime (llama.cpp) and model, the CLIP image encoder, ONNX Runtime,
//! pdfium and UnRAR. Everything is pinned here (URL, size, SHA-256; for UnRAR on
//! Windows, whose only download is RARLab's latest, its publisher's signature):
//! clients choose components by id, never by URL or path. Files land where the
//! server already looks for them (`ai`, `tools`), so an install needs no
//! configuration.
//!
//! Downloads resume (`.part` files under `<data dir>/downloads`), are verified
//! before use, and archives are unpacked into a staging folder first, so a
//! failed install never leaves a half-installed component behind.

use std::fs::{self, File};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::path::{Component as PathPart, Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use stl_core::control::Control;
use utoipa::ToSchema;

use crate::Config;
use crate::ai::AiRuntime;
use crate::download::{self, Watched};
use crate::tools::Tools;
use crate::workers::sha256_file;

/// Where components are managed: a data directory, and the running parts that
/// hold their files (an open library has both; `stl-server components` neither).
#[derive(Clone, Copy)]
pub struct Place<'a> {
    pub config: &'a Config,
    /// Stopped before the AI runtime's files are replaced.
    pub ai: Option<&'a AiRuntime>,
    /// Told to load ONNX Runtime / pdfium again after an install.
    pub tools: Option<&'a Tools>,
}

impl crate::Library {
    /// This library's data directory and the parts that hold its component files.
    pub fn place(&self) -> Place<'_> {
        Place { config: &self.config, ai: Some(&self.ai), tools: Some(&self.tools) }
    }
}

/// How an asset becomes files in the data directory.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unpack {
    /// The download is the file itself, saved as `to`.
    File,
    /// A zip archive extracted into the folder `to`.
    Zip,
    /// A `.tar.gz` extracted into the folder `to`, without its top `strip` folders.
    Tar { strip: usize },
    /// Members of a zip, each saved as its destination (relative to the data
    /// directory; the first is `to`).
    ZipPick(&'static [(&'static str, &'static str)]),
    /// Members of a `.tar.gz`, as [`Unpack::ZipPick`].
    TarPick(&'static [(&'static str, &'static str)]),
    /// A RAR self-extractor (Windows), run once silently (`-s -d<staging>`);
    /// the files it writes, as [`Unpack::ZipPick`].
    SelfExtract(&'static [(&'static str, &'static str)]),
}

/// One file to download.
#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    /// File name of the download (also its name on a mirror).
    pub file: &'static str,
    pub url: String,
    pub sha256: &'static str,
    pub size: u64,
    /// Checked by its Authenticode signature (valid, this signer's name)
    /// instead of `sha256` and `size` (then only an estimate): a download that
    /// always serves the publisher's latest version.
    pub signer: Option<&'static str>,
    pub unpack: Unpack,
    /// Destination relative to the data directory (a file or a folder, see [`Unpack`]).
    pub to: &'static str,
}

impl Asset {
    /// The files it puts in the data directory (none for a folder).
    fn outputs(&self) -> Vec<&'static str> {
        match self.unpack {
            Unpack::File => vec![self.to],
            Unpack::ZipPick(m) | Unpack::TarPick(m) | Unpack::SelfExtract(m) => m.iter().map(|(_, to)| *to).collect(),
            Unpack::Zip | Unpack::Tar { .. } => Vec::new(),
        }
    }
}

const LLAMA: &str = "https://github.com/ggml-org/llama.cpp/releases/download/b9789/";
const QWEN25: &str = "https://huggingface.co/ggml-org/Qwen2.5-VL-3B-Instruct-GGUF/resolve/5037fcf163dd95d1e41d1974465f0898ed108ca2/";
const QWEN3: &str = "https://huggingface.co/Qwen/Qwen3-VL-4B-Instruct-GGUF/resolve/1cd86afb9a95c410a6038ab3b40d8b578c892266/";
// NuGet: Microsoft's ONNX Runtime repository (and its release files) left GitHub in November 2026.
const ORT: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.22.0/";
const ORT_GPU: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.gpu.linux/1.22.0/";
const ORT_DML: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/1.22.0/";
const DIRECTML: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ai.directml/1.15.4/";
/// SHA-256 of the CLIP encoder the server downloads (compute workers' must match).
pub const CLIP_SHA256: &str = "fd6e1402a588279d1723c7534d4bcba5bc0b14b47dfab0e46f8c47b8270d7d40";
const PDFIUM: &str = "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F8230/";
const RARLAB: &str = "https://www.rarlab.com/rar/";
/// The Authenticode signer of RARLab's Windows downloads.
const RARLAB_SIGNER: &str = "win.rar GmbH";

macro_rules! asset {
    ($base:expr, $file:literal, $sha:literal, $size:literal, $unpack:expr, $to:literal) => {
        Asset { file: $file, url: format!("{}{}", $base, $file), sha256: $sha, size: $size, signer: None, unpack: $unpack, to: $to }
    };
}

/// The component ids, in display order.
pub const IDS: [&str; 6] = ["ai_runtime", "ai_model", "clip_model", "onnxruntime", "pdfium", "unrar"];

/// Where the UnRAR component puts its tool (the server uses it when no
/// `unrar` is configured).
pub fn unrar_file() -> &'static str {
    if cfg!(windows) { "tools/UnRAR.exe" } else { "tools/unrar" }
}

/// Which platform's assets this server uses (`None`: not offered here).
pub fn platform() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("windows-x64"),
        ("linux", "x86_64") => Some("linux-x64"),
        _ => None,
    }
}

/// A component's variants on this platform (empty: it has none).
pub fn variants(id: &str) -> &'static [&'static str] {
    match (id, platform()) {
        ("ai_runtime", Some("windows-x64")) => &["cpu", "cuda"],
        ("ai_runtime", Some(_)) => &["cpu"],
        ("onnxruntime", Some("windows-x64")) => &["cpu", "directml"],
        ("onnxruntime", Some(_)) => &["cpu", "cuda"],
        // The AI tagger's model: the ids of `ai::MODELS` (the first is the default).
        ("ai_model", Some(_)) => &["qwen3-vl-4b", "qwen2.5-vl-3b"],
        _ => &[],
    }
}

/// The variant to offer for a component given the GPUs found: CUDA for an
/// NVIDIA card, DirectML on Windows (any DirectX 12 GPU), else the CPU.
fn default_variant(id: &str, gpus: &[&str]) -> Option<&'static str> {
    let vs = variants(id);
    let pick = if gpus.contains(&"nvidia") && vs.contains(&"cuda") {
        "cuda"
    } else if vs.contains(&"directml") {
        "directml"
    } else {
        "cpu"
    };
    vs.iter().copied().find(|v| *v == pick).or(vs.first().copied())
}

/// The assets of a component on this platform (in `variant`, for those with variants).
pub fn assets(id: &str, variant: &str) -> Vec<Asset> {
    let windows = platform() == Some("windows-x64");
    let linux = platform() == Some("linux-x64");
    match id {
        "ai_runtime" if windows && variant == "cuda" => vec![
            asset!(LLAMA, "llama-b9789-bin-win-cuda-12.4-x64.zip", "513021d210e01d65c4ff824a7a76503c3a99e2ed6936c8f50936b646f238ad85", 261_606_759, Unpack::Zip, "ai/bin"),
            asset!(LLAMA, "cudart-llama-bin-win-cuda-12.4-x64.zip", "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6", 391_443_627, Unpack::Zip, "ai/bin"),
        ],
        "ai_runtime" if windows => vec![asset!(
            LLAMA, "llama-b9789-bin-win-cpu-x64.zip", "b5e7b4ba66ae0a885cb670f88bfca35f73e45aeca565f1da4ce437b3a3cbae96", 17_292_034, Unpack::Zip, "ai/bin"
        )],
        "ai_runtime" if linux => vec![asset!(
            LLAMA, "llama-b9789-bin-ubuntu-x64.tar.gz", "549fad25d7dc09cdea17e8c410251bae93ac5451dafce100624c665daceee978", 15_634_777, Unpack::Tar { strip: 1 }, "ai/bin"
        )],
        "ai_model" if (windows || linux) && variant == "qwen2.5-vl-3b" => vec![
            asset!(QWEN25, "Qwen2.5-VL-3B-Instruct-Q4_K_M.gguf", "d02fe9b69ad8cadbbd228e387667af66612c44bed29ffc8eb1e7caf9ac486c12", 1_929_901_056, Unpack::File, "ai/models/Qwen2.5-VL-3B-Instruct-Q4_K_M.gguf"),
            asset!(QWEN25, "mmproj-Qwen2.5-VL-3B-Instruct-f16.gguf", "b9160fe9d814d1fadf68395677468534778b39ac33c2e7561b7b218626e60d5e", 1_338_428_128, Unpack::File, "ai/models/mmproj-Qwen2.5-VL-3B-Instruct-f16.gguf"),
        ],
        "ai_model" if windows || linux => vec![
            asset!(QWEN3, "Qwen3VL-4B-Instruct-Q4_K_M.gguf", "66358cb18bb6b3b1b6675aa412c7a88ef01d228f481184d13668e5201c730a0a", 2_497_281_664, Unpack::File, "ai/models/Qwen3VL-4B-Instruct-Q4_K_M.gguf"),
            asset!(QWEN3, "mmproj-Qwen3VL-4B-Instruct-F16.gguf", "256f3a43bd4205ffef48d6b92715e1e70b5b0e9aef06522584967513a9985331", 836_180_256, Unpack::File, "ai/models/mmproj-Qwen3VL-4B-Instruct-F16.gguf"),
        ],
        "clip_model" if windows || linux => vec![Asset {
            file: "vision_model.onnx",
            url: "https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/d15189d7028b43f1d3e65039190477f6af591c2a/onnx/vision_model.onnx".into(),
            sha256: CLIP_SHA256,
            size: 351_685_709,
            signer: None,
            unpack: Unpack::File,
            to: "models/clip_image_encoder.onnx",
        }],
        // DirectML: ONNX Runtime's DirectML build and the DirectML it was built
        // against (newer than the one in System32; `tools` loads it first).
        "onnxruntime" if windows && variant == "directml" => vec![
            asset!(
                ORT_DML, "microsoft.ml.onnxruntime.directml.1.22.0.nupkg", "29f9872d786236b79aa83f94482f3a17c14297e4833768d6d0ed4883ee732e60", 17_898_472,
                Unpack::ZipPick(&[("runtimes/win-x64/native/onnxruntime.dll", "onnxruntime.dll")]), "onnxruntime.dll"
            ),
            asset!(
                DIRECTML, "microsoft.ai.directml.1.15.4.nupkg", "4e7cb7ddce8cf837a7a75dc029209b520ca0101470fcdf275c1f49736a3615b9", 202_292_617,
                Unpack::ZipPick(&[("bin/x64-win/DirectML.dll", "DirectML.dll")]), "DirectML.dll"
            ),
        ],
        "onnxruntime" if windows => vec![asset!(
            ORT, "microsoft.ml.onnxruntime.1.22.0.nupkg", "d571e63a2329baacb713f441e65ad75284de354db6e1ac435fe4bebbb417986a", 121_402_697,
            Unpack::ZipPick(&[("runtimes/win-x64/native/onnxruntime.dll", "onnxruntime.dll")]), "onnxruntime.dll"
        )],
        // CUDA 12 and cuDNN 9 come from the system (or the container image).
        "onnxruntime" if linux && variant == "cuda" => vec![asset!(
            ORT_GPU, "microsoft.ml.onnxruntime.gpu.linux.1.22.0.nupkg", "d3dabd8235b7a04a67838a3b93437420f1a709528a8d8611e08bedbb08206d1d", 227_384_342,
            Unpack::ZipPick(&[
                ("runtimes/linux-x64/native/libonnxruntime.so", "libonnxruntime.so"),
                ("runtimes/linux-x64/native/libonnxruntime_providers_shared.so", "libonnxruntime_providers_shared.so"),
                ("runtimes/linux-x64/native/libonnxruntime_providers_cuda.so", "libonnxruntime_providers_cuda.so"),
            ]),
            "libonnxruntime.so"
        )],
        "onnxruntime" if linux => vec![asset!(
            ORT, "microsoft.ml.onnxruntime.1.22.0.nupkg", "d571e63a2329baacb713f441e65ad75284de354db6e1ac435fe4bebbb417986a", 121_402_697,
            Unpack::ZipPick(&[("runtimes/linux-x64/native/libonnxruntime.so", "libonnxruntime.so")]), "libonnxruntime.so"
        )],
        "pdfium" if windows => vec![asset!(
            PDFIUM, "pdfium-win-x64.tgz", "87e9e231c61305fb571cd18e2fa19f9d95a2f3604bd2214a82153da9bfaebdfa", 4_169_186,
            Unpack::TarPick(&[("bin/pdfium.dll", "pdfium.dll")]), "pdfium.dll"
        )],
        "pdfium" if linux => vec![asset!(
            PDFIUM, "pdfium-linux-x64.tgz", "c6574db9540041abed514ec5ab51a764a281b9c36bee764b81397ac39ead63a8", 4_045_160,
            Unpack::TarPick(&[("lib/libpdfium.so", "libpdfium.so")]), "libpdfium.so"
        )],
        // RARLab offers no versioned UnRAR for Windows: the latest, checked by
        // its signature, unpacks itself.
        "unrar" if windows => vec![Asset {
            file: "unrarw64.exe",
            url: format!("{RARLAB}unrarw64.exe"),
            sha256: "",
            size: 744_096,
            signer: Some(RARLAB_SIGNER),
            unpack: Unpack::SelfExtract(&[("UnRAR.exe", "tools/UnRAR.exe"), ("license.txt", "tools/unrar-license.txt")]),
            to: "tools/UnRAR.exe",
        }],
        "unrar" if linux => vec![asset!(
            RARLAB, "rarlinux-x64-723.tar.gz", "759b4b6aa0d9f77131882162951193f3a0e54bf60e1d8dc4255aa308accab588", 746_868,
            Unpack::TarPick(&[("rar/unrar", "tools/unrar"), ("rar/license.txt", "tools/unrar-license.txt")]), "tools/unrar"
        )],
        _ => Vec::new(),
    }
}

struct Info {
    label: &'static str,
    enables: &'static str,
    license: &'static str,
    license_url: &'static str,
}

fn info(id: &str) -> Info {
    match id {
        "ai_runtime" => Info {
            label: "AI tagger runtime (llama.cpp b9789)",
            enables: "AI tagger",
            license: "MIT",
            license_url: "https://github.com/ggml-org/llama.cpp/blob/master/LICENSE",
        },
        "ai_model" => Info {
            label: "AI tagger model (GGUF)",
            enables: "AI tagger",
            license: "Apache-2.0 (Qwen3-VL) / Qwen Research License (Qwen2.5-VL)",
            license_url: "https://huggingface.co/Qwen/Qwen3-VL-4B-Instruct/blob/main/LICENSE",
        },
        "clip_model" => Info {
            label: "CLIP image encoder (ViT-B/32, ONNX)",
            enables: "AI image similarity (Find by Image, Duplicates)",
            license: "MIT",
            license_url: "https://github.com/openai/CLIP/blob/main/LICENSE",
        },
        "onnxruntime" => Info {
            label: "ONNX Runtime 1.22.0",
            enables: "AI image similarity (Find by Image, Duplicates)",
            license: "MIT",
            license_url: "https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.22.0/License",
        },
        "unrar" => Info {
            label: if cfg!(windows) { "UnRAR (RARLab, latest)" } else { "UnRAR 7.23 (RARLab)" },
            enables: "Compressed RAR archives (thumbnails, metadata, Rescan)",
            license: "UnRAR freeware",
            license_url: "https://www.rarlab.com/license.htm",
        },
        _ => Info {
            label: "pdfium (chromium 8230)",
            enables: "PDF previews",
            license: "Apache-2.0 / BSD-3-Clause",
            license_url: "https://github.com/bblanchon/pdfium-binaries/blob/master/LICENSE",
        },
    }
}

/// One component as the Maintenance page shows it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ComponentStatus {
    pub id: String,
    pub label: String,
    pub enables: String,
    pub license: String,
    pub license_url: String,
    /// `installed`, `missing`, `external` (configured elsewhere, not managed
    /// here) or `unavailable` (no download for this platform).
    pub state: String,
    /// Where it is, or why it is in that state.
    pub detail: String,
    /// Download sizes per variant (`default` for components without variants).
    pub sizes: Vec<VariantSize>,
    /// Its variants here (`cpu`, `cuda`, `directml`); empty when it has none.
    pub variants: Vec<String>,
    /// The variant to offer, from the GPUs found.
    pub default_variant: Option<String>,
    /// The installed variant.
    pub variant: Option<String>,
}

/// A component's variant and its download size.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VariantSize {
    pub variant: String,
    pub bytes: u64,
}

/// The components, and what this computer can use.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ComponentsInfo {
    pub components: Vec<ComponentStatus>,
    /// `windows-x64`, `linux-x64`, or null when nothing can be downloaded here.
    pub platform: Option<String>,
    /// GPU vendors found: `nvidia`, `amd`, `intel` (on Windows only `nvidia`
    /// is detected).
    pub gpus: Vec<String>,
    /// The execution provider of the loaded CLIP encoder (`CPU`, `CUDA`,
    /// `DirectML`, …); null until it is first used.
    pub clip_provider: Option<String>,
    /// Free space where the data directory is.
    pub free_bytes: Option<u64>,
    /// The data directory the components go into.
    pub data_dir: String,
}

fn lib_name(base: &str) -> String {
    format!("{}{base}{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX)
}

/// The GPU vendors in this machine. Linux: the PCI display devices in sysfs
/// (also visible in containers). Windows: an NVIDIA driver (`nvcuda.dll`).
pub fn gpus() -> Vec<&'static str> {
    let mut found = Vec::new();
    if cfg!(windows) {
        // The Windows folder as the system reports it (no assumed drive).
        let root = std::env::var_os("SystemRoot").or_else(|| std::env::var_os("WINDIR")).map(PathBuf::from);
        if root.is_some_and(|r| r.join("System32").join("nvcuda.dll").is_file()) {
            found.push("nvidia");
        }
    } else {
        for dev in fs::read_dir("/sys/bus/pci/devices").into_iter().flatten().flatten() {
            let read = |f: &str| fs::read_to_string(dev.path().join(f)).unwrap_or_default();
            if let Some(v) = gpu_vendor(&read("class"), &read("vendor"))
                && !found.contains(&v)
            {
                found.push(v);
            }
        }
        if !found.contains(&"nvidia") && Path::new("/proc/driver/nvidia/version").exists() {
            found.push("nvidia");
        }
    }
    found
}

/// The vendor of a PCI device from its sysfs `class` and `vendor`, when it is
/// a display controller (class `0x03xxxx`).
fn gpu_vendor(class: &str, vendor: &str) -> Option<&'static str> {
    if !class.trim().starts_with("0x03") {
        return None;
    }
    match vendor.trim() {
        "0x10de" => Some("nvidia"),
        "0x1002" => Some("amd"),
        "0x8086" => Some("intel"),
        _ => None,
    }
}

/// Free bytes on the volume holding `path`.
pub fn free_bytes(path: &Path) -> Option<u64> {
    imp::free_bytes(path)
}

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    /// The free space on the disk of `path`, for this user.
    pub(super) fn free_bytes(path: &Path) -> Option<u64> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0u64;
        // SAFETY: `wide` is NUL-terminated and outlives the call; the out pointer is valid.
        let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
        (ok != 0).then_some(free)
    }
}

#[cfg(unix)]
mod imp {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    /// The free space on the disk of `path`, for this user.
    pub fn free_bytes(path: &Path) -> Option<u64> {
        let c = CString::new(path.as_os_str().as_bytes()).ok()?;
        // SAFETY: all zeroes is a valid `statvfs`, which holds only numbers.
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: `c` is a valid C string and `st` a properly sized out value.
        let ok = unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0;
        ok.then(|| st.f_bavail as u64 * st.f_frsize as u64)
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    /// Not known on this system.
    pub fn free_bytes(_: &std::path::Path) -> Option<u64> {
        None
    }
}

/// Where a component was found outside the data directory's managed places.
fn external(at: &Place, id: &str) -> Option<String> {
    let c = &at.config;
    let env = |k: &str| std::env::var_os(k).map(|v| format!("{k}={}", v.to_string_lossy()));
    match id {
        "ai_runtime" => c.ai.url.clone().map(|u| format!("ai.url = {u}")).or_else(|| c.ai.llama_server.clone().map(|p| format!("ai.llama_server = {p}"))),
        "ai_model" => c.ai.url.clone().map(|u| format!("ai.url = {u}")).or_else(|| c.ai.model.clone().map(|p| format!("ai.model = {p}"))),
        "clip_model" => env("STLLIBRARY_CLIP_MODEL"),
        "onnxruntime" => c.onnxruntime.clone().map(|p| format!("onnxruntime = {p}")).or_else(|| env("ORT_DYLIB_PATH")).or_else(|| beside_server(&lib_name("onnxruntime"))),
        "pdfium" => c.pdfium.clone().map(|p| format!("pdfium = {p}")).or_else(|| env("STL_PDFIUM_PATH")).or_else(|| beside_server(&lib_name("pdfium"))),
        "unrar" => c.unrar.clone().map(|p| format!("unrar = {p}")),
        _ => None,
    }
}

fn beside_server(name: &str) -> Option<String> {
    let p = std::env::current_exe().ok()?.parent()?.join(name);
    p.is_file().then(|| format!("{} (beside the server)", p.display()))
}

/// A component's installed variant: the AI runtime's `variant.txt`; the AI
/// model in use; for ONNX Runtime, the variant whose extra files (DirectML,
/// the CUDA provider) are present; `cpu` otherwise.
fn installed_variant(data: &Path, id: &str) -> String {
    if id == "ai_model" {
        return installed_ai_model(data).unwrap_or_default().to_string();
    }
    if id == "ai_runtime" {
        return fs::read_to_string(data.join("ai").join("bin").join("variant.txt")).map(|v| v.trim().to_string()).unwrap_or_else(|_| "cpu".into());
    }
    let main = lib_name("onnxruntime");
    let has_extra = |v: &&str| assets(id, v).iter().flat_map(|a| a.outputs()).any(|f| f != main && data.join(f).is_file());
    variants(id).iter().filter(|v| **v != "cpu").find(|v| has_extra(v)).unwrap_or(&"cpu").to_string()
}

/// Whether all of an AI model variant's files are in the data directory.
fn has_ai_model(data: &Path, variant: &str) -> bool {
    let files = assets("ai_model", variant);
    !files.is_empty() && files.iter().all(|a| data.join(a.to).is_file())
}

/// Which AI model is chosen (`ai/models/selected.txt`, written on install).
fn selected_ai_model(data: &Path) -> PathBuf {
    data.join("ai").join("models").join("selected.txt")
}

/// The AI model the tagger uses: the chosen one when its files are there,
/// else the first variant that is installed. Several can be installed.
pub fn installed_ai_model(data: &Path) -> Option<&'static str> {
    let chosen = fs::read_to_string(selected_ai_model(data)).unwrap_or_default();
    let vs = variants("ai_model");
    vs.iter().copied().find(|v| *v == chosen.trim() && has_ai_model(data, v)).or_else(|| vs.iter().copied().find(|v| has_ai_model(data, v)))
}

/// Delete the files every variant of a component puts in the data directory.
fn remove_outputs(data: &Path, id: &str) -> io::Result<()> {
    let names: Vec<&str> = if variants(id).is_empty() { vec![""] } else { variants(id).to_vec() };
    for f in names.iter().flat_map(|v| assets(id, v)).flat_map(|a| a.outputs()) {
        match fs::remove_file(data.join(f)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

fn installed(at: &Place, id: &str) -> Option<String> {
    let data = &at.config.data_dir;
    let file = |rel: &str| {
        let p = data.join(rel);
        p.is_file().then(|| p.display().to_string())
    };
    match id {
        "ai_runtime" => crate::ai::find_exe(&data.join("ai").join("bin")).map(|p| p.display().to_string()),
        "ai_model" => installed_ai_model(data).map(|_| data.join("ai").join("models").display().to_string()),
        "clip_model" => file("models/clip_image_encoder.onnx"),
        "onnxruntime" => file(&lib_name("onnxruntime")),
        "pdfium" => file(&lib_name("pdfium")),
        "unrar" => file(unrar_file()),
        _ => None,
    }
}

/// What the Maintenance page lists.
pub fn status(at: &Place) -> ComponentsInfo {
    let data = &at.config.data_dir;
    let gpus = gpus();
    let components = IDS
        .iter()
        .map(|&id| {
            let i = info(id);
            let sizes: Vec<VariantSize> = if variants(id).is_empty() {
                vec![VariantSize { variant: "default".into(), bytes: assets(id, "").iter().map(|a| a.size).sum() }]
            } else {
                // An AI model already downloaded only needs choosing.
                let bytes = |v: &str| if id == "ai_model" && has_ai_model(data, v) { 0 } else { assets(id, v).iter().map(|a| a.size).sum() };
                variants(id).iter().map(|v| VariantSize { variant: v.to_string(), bytes: bytes(v) }).collect()
            };
            let (state, detail) = if let Some(where_) = external(at, id) {
                ("external", where_)
            } else if let Some(where_) = installed(at, id) {
                ("installed", where_)
            } else if assets(id, variants(id).first().copied().unwrap_or("")).is_empty() {
                ("unavailable", format!("no download for {} {}", std::env::consts::OS, std::env::consts::ARCH))
            } else {
                ("missing", String::new())
            };
            let variant = (!variants(id).is_empty() && state == "installed").then(|| installed_variant(data, id));
            ComponentStatus {
                id: id.into(),
                label: i.label.into(),
                enables: i.enables.into(),
                license: i.license.into(),
                license_url: i.license_url.into(),
                state: state.into(),
                detail,
                sizes,
                variants: variants(id).iter().map(|v| v.to_string()).collect(),
                default_variant: default_variant(id, &gpus).map(str::to_string),
                variant,
            }
        })
        .collect();
    ComponentsInfo {
        components,
        platform: platform().map(str::to_string),
        gpus: gpus.iter().map(|g| g.to_string()).collect(),
        clip_provider: at.tools.and_then(Tools::clip_provider).map(str::to_string),
        free_bytes: free_bytes(data),
        data_dir: data.display().to_string(),
    }
}

// ── downloading ──────────────────────────────────────────────────────────────

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_recv_body(Some(download::LONGEST))
        .user_agent(concat!("stlLibrary/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// Copy `from` to `to` in chunks: at most `cap` bytes, stopping when `ctl` asks
/// (not a checkpoint: a paused download would time out). Progress goes to `ctl`,
/// up to `expected` bytes.
fn copy_bounded(from: &mut impl Read, to: &mut impl Write, cap: u64, ctl: &Control, expected: u64) -> Result<u64, String> {
    let mut buf = vec![0u8; 1 << 20];
    let mut copied = 0u64;
    loop {
        if ctl.stop_requested() {
            return Err("stopped".into());
        }
        let n = from.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(copied);
        }
        if copied + n as u64 > cap {
            return Err(format!("larger than {} MB", cap >> 20));
        }
        to.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        ctl.advance((copied + n as u64).min(expected) - copied.min(expected));
        copied += n as u64;
    }
}

/// Download `url` to `dest`, resuming a `dest.part` left by an earlier try, and
/// check its size and hash. Progress goes to `ctl` (bytes); a stop request
/// keeps the `.part` for the next try.
pub fn download(url: &str, dest: &Path, size: u64, sha256: &str, ctl: &Control) -> Result<(), String> {
    download_checked(url, dest, size, sha256, None, ctl)
}

/// [`download`], or with `signer` a download of unknown size (fetched whole,
/// never resumed: the file behind the URL may have changed) checked by its
/// Authenticode signature instead.
fn download_checked(url: &str, dest: &Path, size: u64, sha256: &str, signer: Option<&str>, ctl: &Control) -> Result<(), String> {
    if let Some(signer) = signer {
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let part = PathBuf::from(format!("{}.part", dest.display()));
        let resp = agent().get(url).call().map_err(|e| format!("download {url}: {e}"))?;
        let mut out = File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
        // The size is only what the file was: allow it to grow, not to be endless.
        let cap = size.saturating_mul(4).max(64 << 20);
        let copied = copy_bounded(&mut Watched::new(resp.into_body().into_reader(), ctl), &mut out, cap, ctl, size);
        drop(out);
        if let Err(e) = copied {
            let _ = fs::remove_file(&part);
            return Err(if e == "stopped" { e } else { format!("download {url}: {e}") });
        }
        if let Err(e) = check_signature(&part, signer) {
            let _ = fs::remove_file(&part);
            return Err(format!("{url}: {e}; the download was deleted"));
        }
        return fs::rename(&part, dest).map_err(|e| format!("{}: {e}", dest.display()));
    }
    if dest.is_file() && fs::metadata(dest).map(|m| m.len()).ok() == Some(size) && sha256_file(dest).ok().as_deref() == Some(sha256) {
        ctl.advance(size);
        return Ok(());
    }
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let part = PathBuf::from(format!("{}.part", dest.display()));
    let mut have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if have > size {
        let _ = fs::remove_file(&part);
        have = 0;
    }
    if have < size {
        let mut req = agent().get(url);
        if have > 0 {
            req = req.header("Range", &format!("bytes={have}-"));
        }
        let resp = req.call().map_err(|e| format!("download {url}: {e}"))?;
        let resumed = resp.status().as_u16() == 206;
        if !resumed {
            have = 0; // the server sent the whole file
        }
        let mut out = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(&part)
            .map_err(|e| format!("{}: {e}", part.display()))?;
        ctl.advance(have);
        let mut reader = Watched::new(resp.into_body().into_reader(), ctl);
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = reader.read(&mut buf).map_err(|e| if ctl.stop_requested() { "stopped".into() } else { format!("download {url}: {e}") })?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| format!("{}: {e}", part.display()))?;
            have += n as u64;
            ctl.advance(n as u64);
        }
        out.flush().map_err(|e| e.to_string())?;
    } else {
        ctl.advance(size);
    }
    if have != size {
        return Err(format!("{url}: got {have} bytes, expected {size}; try again to resume"));
    }
    let got = sha256_file(&part).map_err(|e| e.to_string())?;
    if got != sha256 {
        let _ = fs::remove_file(&part);
        return Err(format!("{url}: the download does not match its checksum (got {got}); it was deleted"));
    }
    fs::rename(&part, dest).map_err(|e| format!("{}: {e}", dest.display()))
}

// ── unpacking ────────────────────────────────────────────────────────────────

/// `name` without its first `strip` folders, refused when it would leave the
/// destination (absolute, `..`, a drive).
fn safe_relative(name: &str, strip: usize) -> Option<PathBuf> {
    let parts: Vec<&str> = name.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").collect();
    if parts.iter().any(|p| *p == ".." || p.contains(':')) || name.starts_with('/') || name.starts_with('\\') {
        return None;
    }
    let kept: PathBuf = parts.iter().skip(strip).collect();
    let ok = kept.components().all(|c| matches!(c, PathPart::Normal(_)));
    (ok && !kept.as_os_str().is_empty()).then_some(kept)
}

/// Where a picked member is unpacked: `into/<its index in picks>`.
fn picked(into: &Path, picks: &[(&str, &str)], name: &str) -> Option<PathBuf> {
    picks.iter().position(|(m, _)| *m == name).map(|i| into.join(i.to_string()))
}

/// Fails unless every picked member was unpacked.
fn check_picks(archive: &Path, into: &Path, picks: &[(&str, &str)]) -> Result<(), String> {
    match picks.iter().enumerate().find(|(i, _)| !into.join(i.to_string()).is_file()) {
        Some((_, (member, _))) => Err(format!("{} does not contain {member}", archive.display())),
        None => Ok(()),
    }
}

/// Unpack a zip into `into`, or with `picks` only those members (see [`picked`]).
fn unpack_zip(archive: &Path, into: &Path, picks: Option<&[(&str, &str)]>) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(File::open(archive).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", archive.display()))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map(|n| n.to_string()).map_err(|e| e.to_string())?;
        let target = match picks {
            Some(p) => match picked(into, p, &name) {
                Some(t) => t,
                None => continue,
            },
            None => match safe_relative(&name, 0) {
                Some(rel) => into.join(rel),
                None => return Err(format!("{}: unsafe member {name:?}", archive.display())),
            },
        };
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let mut out = File::create(&target).map_err(|e| format!("{}: {e}", target.display()))?;
        io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }
    picks.map_or(Ok(()), |p| check_picks(archive, into, p))
}

/// Unpack a `.tar.gz` as [`unpack_zip`], without the top `strip` folders.
fn unpack_tar(archive: &Path, into: &Path, strip: usize, picks: Option<&[(&str, &str)]>) -> Result<(), String> {
    fs::create_dir_all(into).map_err(|e| e.to_string())?;
    let root = into.canonicalize().map_err(|e| format!("{}: {e}", into.display()))?;
    let gz = flate2::read::GzDecoder::new(File::open(archive).map_err(|e| e.to_string())?);
    let mut tar = tar::Archive::new(gz);
    tar.set_preserve_permissions(true);
    for entry in tar.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let name = entry.path().map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
        let target = match picks {
            Some(p) => match picked(into, p, name.trim_start_matches("./")) {
                Some(t) => t,
                None => continue,
            },
            None => match safe_relative(&name, strip) {
                Some(rel) => into.join(rel),
                None if name.split('/').filter(|p| !p.is_empty() && *p != ".").count() <= strip => continue, // the stripped folders
                None => return Err(format!("{}: unsafe member {name:?}", archive.display())),
            },
        };
        let kind = entry.header().entry_type();
        if kind.is_hard_link() {
            // `unpack` would take its target from where the server runs.
            return Err(format!("{}: hard link {name:?}", archive.display()));
        }
        if kind.is_symlink() {
            // Symlinks stay links (the llama.cpp libraries' version names), pointing inside.
            let link = entry.link_name().map_err(|e| e.to_string())?.ok_or_else(|| format!("{}: link {name:?} without a target", archive.display()))?;
            let rel = target.strip_prefix(into).map_err(|e| e.to_string())?;
            if !link_stays_inside(rel.parent().unwrap_or(Path::new("")), &link) {
                return Err(format!("{}: link {name:?} points outside ({})", archive.display(), link.display()));
            }
        }
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            // An earlier link in the path must not lead out of the folder either.
            let real = dir.canonicalize().map_err(|e| format!("{}: {e}", dir.display()))?;
            if !real.starts_with(&root) {
                return Err(format!("{}: member {name:?} would be written outside", archive.display()));
            }
        }
        // `unpack` writes where it is told: the checks above keep that inside `into`.
        entry.unpack(&target).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    picks.map_or(Ok(()), |p| check_picks(archive, into, p))
}

/// Whether a link in folder `dir` (relative to the unpacking folder) to `link` stays inside
/// that folder: a relative target that never climbs above it.
fn link_stays_inside(dir: &Path, link: &Path) -> bool {
    let mut depth = dir.components().filter(|c| matches!(c, PathPart::Normal(_))).count();
    for part in link.components() {
        match part {
            PathPart::Normal(p) if !p.to_string_lossy().contains(':') => depth += 1,
            PathPart::CurDir => {}
            PathPart::ParentDir if depth > 0 => depth -= 1,
            _ => return false, // above the folder, absolute, a drive or a stream name
        }
    }
    true
}

/// Run a RAR self-extractor silently into `into`, then name its files as
/// [`picked`] expects. The archive's signature was checked when downloaded.
fn self_extract(archive: &Path, into: &Path, picks: &[(&str, &str)]) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("self-extracting downloads run on Windows only".into());
    }
    let out = into.join("x");
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(archive);
    cmd.arg("-s").arg(format!("-d{}", out.display()));
    stl_proc::no_window(&mut cmd);
    let status = cmd.status().map_err(|e| format!("{}: {e}", archive.display()))?;
    if !status.success() {
        return Err(format!("{} did not unpack ({status})", archive.display()));
    }
    for (i, (member, _)) in picks.iter().enumerate() {
        let from = out.join(member);
        if !from.is_file() {
            return Err(format!("{} does not contain {member}", archive.display()));
        }
        fs::rename(&from, into.join(i.to_string())).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Fails unless `path` carries a valid Authenticode signature by `signer`
/// (Windows' own check, through PowerShell's `Get-AuthenticodeSignature`).
fn check_signature(path: &Path, signer: &str) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("signed downloads are checked on Windows only".into());
    }
    let quoted = path.display().to_string().replace('\'', "''");
    let script = format!(
        "$s = Get-AuthenticodeSignature -LiteralPath '{quoted}'; $s.Status.ToString(); \
         if ($s.SignerCertificate) {{ $s.SignerCertificate.GetNameInfo('SimpleName', $false) }}"
    );
    let mut cmd = std::process::Command::new("powershell");
    // Started from PowerShell 7, Windows PowerShell would take its module path
    // and fail to load `Get-AuthenticodeSignature`.
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]).env_remove("PSModulePath");
    stl_proc::no_window(&mut cmd);
    let out = cmd.output().map_err(|e| format!("cannot check the signature: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines().map(str::trim);
    match (lines.next(), lines.next()) {
        (Some("Valid"), Some(name)) if name == signer => Ok(()),
        (Some("Valid"), name) => Err(format!("signed by {}, not by {signer}", name.unwrap_or("nobody"))),
        (Some(status), _) => Err(format!("its signature is not valid ({status})")),
        (None, _) => Err(format!("its signature could not be checked: {}", String::from_utf8_lossy(&out.stderr).trim())),
    }
}

/// Move everything in `from` into `to`, replacing files of the same name.
fn merge_into(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for e in fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let dest = to.join(e.file_name());
        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            merge_into(&e.path(), &dest)?;
        } else {
            if dest.is_file() || dest.is_symlink() {
                fs::remove_file(&dest).map_err(|x| format!("{}: {x} (is it in use?)", dest.display()))?;
            }
            fs::rename(e.path(), &dest).map_err(|x| format!("{}: {x}", dest.display()))?;
        }
    }
    Ok(())
}

/// Download and put one asset in place under `data`. `mirror`: a base URL
/// that replaces the asset's own (the file name is appended).
fn install_asset(data: &Path, asset: &Asset, mirror: Option<&str>, ctl: &Control) -> Result<(), String> {
    let url = match mirror {
        Some(m) => format!("{}/{}", m.trim_end_matches('/'), asset.file),
        None => asset.url.clone(),
    };
    let target = data.join(asset.to);
    if asset.unpack == Unpack::File {
        return download_checked(&url, &target, asset.size, asset.sha256, asset.signer, ctl);
    }
    let archive = data.join("downloads").join(asset.file);
    download_checked(&url, &archive, asset.size, asset.sha256, asset.signer, ctl)?;
    let staging = data.join("downloads").join(format!(".unpack-{}", asset.file));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let result = (|| match asset.unpack {
        Unpack::Zip => {
            unpack_zip(&archive, &staging, None)?;
            merge_into(&staging, &target)
        }
        Unpack::Tar { strip } => {
            unpack_tar(&archive, &staging, strip, None)?;
            merge_into(&staging, &target)
        }
        Unpack::ZipPick(picks) | Unpack::TarPick(picks) | Unpack::SelfExtract(picks) => {
            match asset.unpack {
                Unpack::ZipPick(_) => unpack_zip(&archive, &staging, Some(picks))?,
                Unpack::TarPick(_) => unpack_tar(&archive, &staging, 0, Some(picks))?,
                _ => self_extract(&archive, &staging, picks)?,
            }
            for (i, (_, to)) in picks.iter().enumerate() {
                let target = data.join(to);
                if let Some(dir) = target.parent() {
                    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                if target.exists() {
                    fs::remove_file(&target).map_err(|e| format!("{}: {e} (is it in use? restart the server first)", target.display()))?;
                }
                fs::rename(staging.join(i.to_string()), &target).map_err(|e| format!("{}: {e}", target.display()))?;
            }
            Ok(())
        }
        Unpack::File => unreachable!("handled above"),
    })();
    let _ = fs::remove_dir_all(&staging);
    if result.is_ok() {
        let _ = fs::remove_file(&archive);
    }
    result
}

/// Install components, each in its variant from `chosen` (id → variant) or
/// its default. Already installed ones are skipped, unless another variant is
/// asked for.
pub fn install(at: &Place, ctl: &Control, log: &dyn Fn(String), ids: &[String], chosen: &BTreeMap<String, String>) -> Result<usize, String> {
    let data = &at.config.data_dir;
    let gpus = gpus();
    let mut plan: Vec<(String, String, Vec<Asset>)> = Vec::new();
    for id in ids {
        if let Some(where_) = external(at, id) {
            log(format!("{}: configured elsewhere ({where_}); skipped", info(id).label));
            continue;
        }
        let variant = chosen.get(id).map(String::as_str).or(default_variant(id, &gpus)).unwrap_or("").to_string();
        if id == "ai_model" && has_ai_model(data, &variant) {
            // Already downloaded: only switch to it.
            if let Some(ai) = at.ai {
                ai.stop();
            }
            fs::write(selected_ai_model(data), &variant).map_err(|e| e.to_string())?;
            log(format!("{}: using {variant}", info(id).label));
            continue;
        }
        let present = installed(at, id).is_some();
        if present && (variants(id).is_empty() || installed_variant(data, id) == variant) {
            log(format!("{}: already installed", info(id).label));
            continue;
        }
        let assets = assets(id, &variant);
        if assets.is_empty() {
            return Err(format!("{} has no download for this platform", info(id).label));
        }
        plan.push((id.clone(), variant, assets));
    }
    let total: u64 = plan.iter().flat_map(|(_, _, a)| a.iter().map(|a| a.size)).sum();
    if total == 0 {
        return Ok(0);
    }
    // Archives are unpacked beside their download: count them twice.
    let needed: u64 = plan.iter().flat_map(|(_, _, a)| a.iter().map(|a| if a.unpack == Unpack::File { a.size } else { a.size * 3 })).sum();
    if let Some(free) = free_bytes(data)
        && free < needed
    {
        return Err(format!("not enough disk space: {} MB needed, {} MB free", needed / 1_000_000, free / 1_000_000));
    }
    ctl.set_total(total);
    let mirror = at.config.components_mirror.clone();
    for (id, variant, assets) in &plan {
        let label = match variant.as_str() {
            "" => info(id).label.to_string(),
            v => format!("{} ({v})", info(id).label),
        };
        log(format!("{label}: downloading {} MB…", assets.iter().map(|a| a.size).sum::<u64>() / 1_000_000));
        if id.starts_with("ai_")
            && let Some(ai) = at.ai
        {
            ai.stop(); // a running llama-server keeps its files locked
        }
        if id == "ai_runtime" {
            if installed(at, id).is_some() {
                let _ = fs::remove_dir_all(data.join("ai").join("bin"));
            }
        } else if id != "ai_model" && installed(at, id).is_some() {
            // Another variant: none of its files may stay (they decide the variant).
            remove_outputs(data, id).map_err(|e| format!("{label}: {e} (it is in use; restart the server and try again)"))?;
        }
        for a in assets {
            install_asset(data, a, mirror.as_deref(), ctl)?;
        }
        if id == "ai_runtime" {
            fs::write(data.join("ai").join("bin").join("variant.txt"), variant).map_err(|e| e.to_string())?;
        }
        if id == "ai_model" {
            fs::write(selected_ai_model(data), variant).map_err(|e| e.to_string())?;
        }
        log(format!("{label}: installed"));
        if id == "onnxruntime" && at.tools.is_some_and(Tools::ort_loaded) {
            log("ONNX Runtime is already loaded: restart the server to use the new one".into());
        }
    }
    if let Some(t) = at.tools {
        t.retry();
    } // load ONNX Runtime / pdfium on next use
    Ok(plan.len())
}

/// Remove installed components (their files under the data directory only).
pub fn remove(at: &Place, log: &dyn Fn(String), ids: &[String]) -> Result<usize, String> {
    let data = &at.config.data_dir;
    let mut removed = 0;
    for id in ids {
        if installed(at, id).is_none() {
            continue;
        }
        let result = match id.as_str() {
            "ai_runtime" => {
                if let Some(ai) = at.ai {
                    ai.stop();
                }
                fs::remove_dir_all(data.join("ai").join("bin"))
            }
            "ai_model" => {
                if let Some(ai) = at.ai {
                    ai.stop();
                }
                remove_outputs(data, id)
            }
            _ => remove_outputs(data, id),
        };
        match result {
            Ok(()) => {
                removed += 1;
                log(format!("{}: removed", info(id).label));
            }
            Err(e) => log(format!("{}: {e} (it may be in use; restart the server and try again)", info(id).label)),
        }
    }
    Ok(removed)
}

// ── command line ─────────────────────────────────────────────────────────────

/// One line of `stl-server components install|remove` output (JSON per line).
#[derive(Debug, Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CliLine {
    Log(String),
    /// Bytes done and in all.
    Progress(u64, u64),
    Done(String),
    Error(String),
}

fn emit(line: &CliLine) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{}", serde_json::to_string(line).unwrap_or_default());
    let _ = out.flush();
}

/// `stl-server components status|install|remove [ID…] [--variant ID=VARIANT]… [--data-dir DIR]`:
/// the Maintenance page's components for a data directory without opening its
/// library (the desktop app uses it for its compute worker's folder). `status`
/// prints [`ComponentsInfo`] as JSON; the others print [`CliLine`]s.
pub fn cli(args: &[String]) -> Result<(), String> {
    let usage = "usage: stl-server components status|install|remove [ID...] [--variant ID=VARIANT]... [--data-dir DIR]";
    let (action, rest) = args.split_first().ok_or(usage)?;
    let (mut ids, mut chosen, mut config_args) = (Vec::new(), BTreeMap::new(), Vec::new());
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--variant" => {
                let (id, v) = it.next().and_then(|s| s.split_once('=')).ok_or(usage)?;
                chosen.insert(id.to_string(), v.to_string());
            }
            "--data-dir" => config_args.extend([a.clone(), it.next().ok_or(usage)?.clone()]),
            id if IDS.contains(&id) => ids.push(id.to_string()),
            other => return Err(format!("unknown component {other:?} (one of {IDS:?})")),
        }
    }
    if chosen.iter().any(|(id, v)| !variants(id).contains(&v.as_str())) {
        return Err(format!("unknown variant in {chosen:?}"));
    }
    let config = Config::load(&config_args)?;
    fs::create_dir_all(&config.data_dir).map_err(|e| format!("{}: {e}", config.data_dir.display()))?;
    let at = Place { config: &config, ai: None, tools: None };
    let log = |line: String| emit(&CliLine::Log(line));
    let result = match action.as_str() {
        "status" => {
            println!("{}", serde_json::to_string(&status(&at)).map_err(|e| e.to_string())?);
            return Ok(());
        }
        "install" if !ids.is_empty() => {
            let ctl = Control::new();
            let done = std::sync::atomic::AtomicBool::new(false);
            std::thread::scope(|s| {
                s.spawn(|| {
                    while !done.load(std::sync::atomic::Ordering::Relaxed) {
                        let (d, t) = ctl.progress();
                        if t > 0 {
                            emit(&CliLine::Progress(d, t));
                        }
                        std::thread::sleep(Duration::from_millis(500));
                    }
                });
                let r = install(&at, &ctl, &log, &ids, &chosen).map(|n| format!("{n} component(s) installed"));
                done.store(true, std::sync::atomic::Ordering::Relaxed);
                r
            })
        }
        "remove" if !ids.is_empty() => remove(&at, &log, &ids).map(|n| format!("{n} component(s) removed")),
        _ => return Err(usage.into()),
    };
    match result {
        Ok(msg) => {
            emit(&CliLine::Done(msg));
            Ok(())
        }
        Err(e) => {
            emit(&CliLine::Error(e.clone()));
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    use sha2::{Digest, Sha256};

    use super::*;

    /// A download of unknown size is copied in chunks: capped, stoppable, its
    /// progress at most the expected size.
    #[test]
    fn bounded_copies() {
        let ctl = Control::new();
        ctl.set_total(2000);
        let mut out = Vec::new();
        assert_eq!(copy_bounded(&mut &[7u8; 3000][..], &mut out, 5000, &ctl, 1000), Ok(3000));
        assert_eq!((out.len(), ctl.progress().0), (3000, 1000));
        assert!(copy_bounded(&mut &[7u8; 3000][..], &mut Vec::new(), 2000, &ctl, 1000).unwrap_err().starts_with("larger than"));
        ctl.request_stop();
        assert_eq!(copy_bounded(&mut &[7u8; 10][..], &mut Vec::new(), 2000, &ctl, 10), Err("stopped".into()));
    }

    fn sha(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A tiny HTTP server for `files` (name → bytes) that honours `Range`.
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let files = files.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut first = String::new();
                    reader.read_line(&mut first).unwrap();
                    let mut range = 0usize;
                    loop {
                        let mut l = String::new();
                        reader.read_line(&mut l).unwrap();
                        if l.trim().is_empty() {
                            break;
                        }
                        if let Some(r) = l.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            range = r.trim().trim_end_matches('-').parse().unwrap_or(0);
                        }
                    }
                    let path = first.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/').to_string();
                    let mut out = stream;
                    match files.iter().find(|(n, _)| *n == path) {
                        Some((_, body)) => {
                            let part = &body[range.min(body.len())..];
                            let status = if range > 0 { "206 Partial Content" } else { "200 OK" };
                            write!(out, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", part.len()).unwrap();
                            out.write_all(part).unwrap();
                        }
                        None => write!(out, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap(),
                    }
                });
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn a_download_that_goes_silent_can_be_stopped() {
        let dir = tempfile::tempdir().unwrap();
        for signer in [None, Some("Somebody")] {
            let got = download::tests::stopped_while_silent(|url, ctl| download_checked(url, &dir.path().join("a"), 1000, "", signer, ctl));
            assert_eq!(got, Err("stopped".into()));
        }
    }

    fn zip_of(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        for (n, d) in members {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn tgz_of(members: &[(&str, &[u8])]) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut t = tar::Builder::new(gz);
        for (n, d) in members {
            let mut h = tar::Header::new_gnu();
            h.set_size(d.len() as u64);
            h.set_mode(0o755);
            h.set_cksum();
            t.append_data(&mut h, n, *d).unwrap();
        }
        t.into_inner().unwrap().finish().unwrap()
    }

    /// A `.tar.gz` of links: `(name, target, hard)`, then a file `file`.
    fn tgz_links(links: &[(&str, &str, bool)], file: Option<&str>) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut t = tar::Builder::new(gz);
        for (n, target, hard) in links {
            let mut h = tar::Header::new_gnu();
            h.set_entry_type(if *hard { tar::EntryType::Link } else { tar::EntryType::Symlink });
            h.set_size(0);
            t.append_link(&mut h, n, target).unwrap();
        }
        if let Some(f) = file {
            let mut h = tar::Header::new_gnu();
            h.set_size(1);
            h.set_mode(0o644);
            h.set_cksum();
            t.append_data(&mut h, f, &b"x"[..]).unwrap();
        }
        t.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn tar_links_stay_inside_the_folder() {
        assert!(link_stays_inside(Path::new("lib"), Path::new("libllama.so.1")));
        assert!(link_stays_inside(Path::new("lib/x"), Path::new("../y")));
        assert!(!link_stays_inside(Path::new(""), Path::new("../outside")));
        assert!(!link_stays_inside(Path::new("lib"), Path::new("../../outside")));
        assert!(!link_stays_inside(Path::new(""), Path::new("/usr/lib")));
        assert!(!link_stays_inside(Path::new(""), Path::new("C:/Windows")));
        let dir = tempfile::tempdir().unwrap();
        for (links, file) in [
            (&[("lib", "/usr/lib", false)][..], Some("lib/x")),
            (&[("lib", "../outside", false)][..], Some("lib/x")),
            (&[("passwd", "/etc/passwd", true)][..], None),
            (&[("copy", "bin/real", true)][..], None),
        ] {
            let archive = dir.path().join("a.tar.gz");
            fs::write(&archive, tgz_links(links, file)).unwrap();
            let into = dir.path().join("into");
            let err = unpack_tar(&archive, &into, 0, None).unwrap_err();
            assert!(err.contains("link"), "{links:?}: {err}");
            assert!(!dir.path().join("outside").exists());
            let _ = fs::remove_dir_all(&into);
        }
    }

    #[cfg(unix)]
    #[test]
    fn tar_links_inside_the_folder_unpack() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.tar.gz");
        std::fs::write(&archive, tgz_links(&[("lib/libx.so", "libx.so.1", false)], Some("lib/libx.so.1"))).unwrap();
        let into = dir.path().join("into");
        unpack_tar(&archive, &into, 0, None).unwrap();
        assert_eq!(std::fs::read(into.join("lib/libx.so")).unwrap(), b"x");
        // A link left by an earlier member does not lead a later one outside.
        std::fs::create_dir_all(dir.path().join("outside")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("outside"), into.join("out")).unwrap();
        std::fs::write(&archive, tgz_of(&[("out/x", b"x")])).unwrap();
        assert!(unpack_tar(&archive, &into, 0, None).unwrap_err().contains("outside"));
        assert!(!dir.path().join("outside/x").exists());
    }

    fn asset(file: &'static str, body: &[u8], unpack: Unpack, to: &'static str) -> Asset {
        let sha: &'static str = Box::leak(sha(body).into_boxed_str());
        Asset { file, url: String::new(), sha256: sha, size: body.len() as u64, signer: None, unpack, to }
    }

    #[test]
    fn manifest_is_complete_here() {
        if platform().is_none() {
            return;
        }
        for id in IDS {
            let vs = if variants(id).is_empty() { vec![""] } else { variants(id).to_vec() };
            for v in vs {
                let a = assets(id, v);
                assert!(!a.is_empty(), "{id} {v}");
                // Pinned by checksum, or (UnRAR on Windows) by its publisher's signature.
                assert!(a.iter().all(|a| (a.sha256.len() == 64 || a.signer.is_some()) && a.size > 0 && a.url.ends_with(a.file)), "{id} {v}");
                assert!(a.iter().all(|a| a.outputs().first().is_none_or(|o| *o == a.to)), "{id} {v}: `to` is the first output");
            }
        }
    }

    #[test]
    fn gpus_and_default_variants() {
        assert_eq!(gpu_vendor("0x030000
", "0x10de
"), Some("nvidia"));
        assert_eq!(gpu_vendor("0x030200", "0x1002"), Some("amd"));
        assert_eq!(gpu_vendor("0x038000", "0x8086"), Some("intel"));
        assert_eq!(gpu_vendor("0x060400", "0x8086"), None, "a PCI bridge is no GPU");
        assert_eq!(gpu_vendor("0x030000", "0x1234"), None);
        match platform() {
            Some("windows-x64") => {
                assert_eq!(default_variant("onnxruntime", &[]), Some("directml"));
                assert_eq!(default_variant("ai_runtime", &["nvidia"]), Some("cuda"));
                assert_eq!(default_variant("ai_runtime", &["amd"]), Some("cpu"));
            }
            Some(_) => {
                assert_eq!(default_variant("onnxruntime", &["intel", "nvidia"]), Some("cuda"));
                assert_eq!(default_variant("onnxruntime", &["amd"]), Some("cpu"));
                assert_eq!(default_variant("ai_runtime", &["nvidia"]), Some("cpu"));
            }
            None => assert_eq!(default_variant("onnxruntime", &["nvidia"]), None),
        }
        assert_eq!(default_variant("pdfium", &["nvidia"]), None);
    }

    #[test]
    fn onnx_variant_follows_its_files() {
        if platform().is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        fs::write(data.join(lib_name("onnxruntime")), b"x").unwrap();
        assert_eq!(installed_variant(data, "onnxruntime"), "cpu");
        let gpu = variants("onnxruntime")[1];
        for a in assets("onnxruntime", gpu) {
            for f in a.outputs() {
                fs::write(data.join(f), b"x").unwrap();
            }
        }
        assert_eq!(installed_variant(data, "onnxruntime"), gpu);
        remove_outputs(data, "onnxruntime").unwrap();
        assert_eq!(fs::read_dir(data).unwrap().count(), 0, "every variant's files are removed");
    }

    #[test]
    fn ai_models_are_chosen_among_the_installed() {
        if platform().is_none() {
            return;
        }
        let names = |v: &str| assets("ai_model", v).iter().map(|a| a.to.rsplit('/').next().unwrap()).collect::<Vec<_>>();
        assert_eq!(variants("ai_model"), crate::ai::MODELS.map(|m| m.id), "the runtime knows every model");
        for m in &crate::ai::MODELS {
            assert_eq!(names(m.id), [m.file, m.mmproj], "{}", m.id);
        }
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        fs::create_dir_all(data.join("ai/models")).unwrap();
        assert_eq!(installed_ai_model(data), None);
        let put = |v: &str| assets("ai_model", v).iter().for_each(|a| fs::write(data.join(a.to), b"x").unwrap());
        put("qwen2.5-vl-3b");
        assert_eq!(installed_ai_model(data), Some("qwen2.5-vl-3b"), "an older install keeps working");
        put("qwen3-vl-4b");
        assert_eq!(installed_ai_model(data), Some("qwen3-vl-4b"), "without a choice: the default");
        // Choosing a downloaded model downloads nothing and switches to it.
        let config = Config::resolve(&[], |k: &str| (k == "STL_DATA_DIR").then(|| data.display().to_string())).unwrap();
        let at = Place { config: &config, ai: None, tools: None };
        let chosen = BTreeMap::from([("ai_model".to_string(), "qwen2.5-vl-3b".to_string())]);
        assert_eq!(install(&at, &Control::new(), &|_| {}, &["ai_model".into()], &chosen).unwrap(), 0);
        assert_eq!(installed_ai_model(data), Some("qwen2.5-vl-3b"));
        assert_eq!(installed_variant(data, "ai_model"), "qwen2.5-vl-3b");
        assert!(status(&at).components.iter().find(|c| c.id == "ai_model").unwrap().sizes.iter().all(|s| s.bytes == 0));
    }

    #[test]
    fn downloads_resume_verify_and_unpack() {
        let model = b"model bytes".repeat(1000);
        let exe = b"MZ fake llama".to_vec();
        let zip = zip_of(&[("llama-server.exe", &exe), ("ggml.dll", b"dll")]);
        let tgz = tgz_of(&[("pkg/lib/libthing.so.1", b"so"), ("pkg/README", b"r")]);
        let base = serve(vec![
            ("model.gguf", model.clone()),
            ("llama.zip", zip.clone()),
            ("pkg.tgz", tgz.clone()),
            ("bad.bin", b"tampered".to_vec()),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let ctl = Control::new();

        // A file, resumed from a partial download.
        let a = asset("model.gguf", &model, Unpack::File, "ai/models/model.gguf");
        fs::create_dir_all(data.join("ai/models")).unwrap();
        fs::write(data.join("ai/models/model.gguf.part"), &model[..500]).unwrap();
        install_asset(data, &a, Some(&base), &ctl).unwrap();
        assert_eq!(fs::read(data.join("ai/models/model.gguf")).unwrap(), model);
        assert!(!data.join("ai/models/model.gguf.part").exists());

        // A zip into a folder; a tar member picked and renamed.
        install_asset(data, &asset("llama.zip", &zip, Unpack::Zip, "ai/bin"), Some(&base), &ctl).unwrap();
        assert_eq!(fs::read(data.join("ai/bin/llama-server.exe")).unwrap(), exe);
        let picks: &'static [(&str, &str)] = &[("pkg/lib/libthing.so.1", "libthing.so"), ("pkg/README", "docs/README")];
        install_asset(data, &asset("pkg.tgz", &tgz, Unpack::TarPick(picks), "libthing.so"), Some(&base), &ctl).unwrap();
        assert_eq!(fs::read(data.join("libthing.so")).unwrap(), b"so");
        assert_eq!(fs::read(data.join("docs/README")).unwrap(), b"r");
        let missing: &'static [(&str, &str)] = &[("pkg/README", "r2"), ("pkg/nothing", "n")];
        let err = install_asset(data, &asset("pkg.tgz", &tgz, Unpack::TarPick(missing), "r2"), Some(&base), &ctl).unwrap_err();
        assert!(err.contains("does not contain pkg/nothing") && !data.join("r2").exists(), "{err}");
        install_asset(data, &asset("pkg.tgz", &tgz, Unpack::Tar { strip: 1 }, "out"), Some(&base), &ctl).unwrap();
        assert_eq!(fs::read(data.join("out/lib/libthing.so.1")).unwrap(), b"so");
        assert!(!data.join("downloads/pkg.tgz").exists(), "archives are deleted after unpacking");

        // A checksum mismatch is refused and leaves nothing behind.
        let mut bad = asset("bad.bin", b"original", Unpack::File, "bad.bin");
        bad.size = 8;
        let err = install_asset(data, &bad, Some(&base), &ctl).unwrap_err();
        assert!(err.contains("checksum"), "{err}");
        assert!(!data.join("bad.bin").exists() && !data.join("bad.bin.part").exists());
    }

    #[test]
    fn command_line_checks_its_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_string_lossy().into_owned();
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).chain(["--data-dir".into(), d.clone()]).collect::<Vec<_>>();
        assert!(cli(&args(&["install", "everything"])).unwrap_err().contains("unknown component"));
        assert!(cli(&args(&["install", "pdfium", "--variant", "pdfium=cuda"])).unwrap_err().contains("unknown variant"));
        assert!(cli(&args(&["install"])).unwrap_err().starts_with("usage"));
        assert!(cli(&args(&["status"])).is_ok());
        assert_eq!(serde_json::to_string(&CliLine::Progress(1, 2)).unwrap(), r#"{"progress":[1,2]}"#);
    }

    #[test]
    fn unsafe_names_are_refused() {
        assert_eq!(safe_relative("a/b.dll", 0), Some(PathBuf::from("a").join("b.dll")));
        assert_eq!(safe_relative("top/a.so", 1), Some(PathBuf::from("a.so")));
        assert_eq!(safe_relative("../evil", 0), None);
        assert_eq!(safe_relative("/etc/passwd", 0), None);
        assert_eq!(safe_relative("C:/x", 0), None);
        let dir = tempfile::tempdir().unwrap();
        let zip = zip_of(&[("../escape.txt", b"x")]);
        let path = dir.path().join("e.zip");
        fs::write(&path, zip).unwrap();
        assert!(unpack_zip(&path, &dir.path().join("out"), None).is_err());
        assert!(!dir.path().join("escape.txt").exists());
    }

    #[cfg(windows)]
    #[test]
    fn signatures_are_checked() {
        let dir = tempfile::tempdir().unwrap();
        let unsigned = dir.path().join("it's unsigned.exe");
        fs::write(&unsigned, b"MZ").unwrap();
        let err = check_signature(&unsigned, RARLAB_SIGNER).unwrap_err();
        assert!(err.contains("not valid"), "{err}");
        // Signed, but by someone else.
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
        let err = check_signature(&root.join("System32").join("notepad.exe"), RARLAB_SIGNER).unwrap_err();
        assert!(err.contains("Microsoft"), "{err}");
    }
}
