//! Seeded random mutations of real inputs, for the readers of files that come from the
//! internet: archive catalogs and members (ZIP, 7z, RAR), thumbnails (JPEG, PNG, GIF, AVIF),
//! drawn models, sidecars, model web pages, path patterns. Each mutated input must give a result or an
//! error, never a panic, within a time bound. Few iterations here, so `cargo test` stays
//! quick: `STL_MUTATIONS=<n>` runs n per seed. Deeper runs: the cargo-fuzz targets in
//! `rust/fuzz/` (nightly). A crash found becomes an ordinary test of its reader.

use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::{Duration, Instant};

use stl_core::{archive, path_pattern, render, thumbnail, webpage};

/// The longest one reader call may take on a mutated input (debug build, slow machines).
const TIME_LIMIT: Duration = Duration::from_secs(20);

fn iterations(default: usize) -> usize {
    std::env::var("STL_MUTATIONS").ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// xorshift64*: the same mutations on every run, so a failure can be replayed.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

const INTERESTING: &[u8] = &[0x00, 0x01, 0x7f, 0x80, 0xfe, 0xff];

/// `seed` changed by one to four of: a flipped bit, an interesting byte, an interesting
/// little-endian u32 (sizes, offsets, counts), a cut, a repeated or removed run, random bytes.
fn mutate(seed: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut d = seed.to_vec();
    for _ in 0..1 + rng.below(4) {
        if d.is_empty() {
            d.push(rng.next() as u8);
            continue;
        }
        let at = rng.below(d.len());
        match rng.below(7) {
            0 => d[at] ^= 1 << rng.below(8),
            1 => d[at] = INTERESTING[rng.below(INTERESTING.len())],
            2 => {
                let v: u32 = [0, 1, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff, 0x0001_0000, d.len() as u32][rng.below(7)];
                for (i, b) in v.to_le_bytes().iter().enumerate() {
                    if let Some(x) = d.get_mut(at + i) {
                        *x = *b;
                    }
                }
            }
            3 => d.truncate(at),
            4 => {
                let len = 1 + rng.below(64.min(d.len() - at));
                let run = d[at..at + len].to_vec();
                let to = rng.below(d.len());
                d.splice(to..to, run);
            }
            5 => {
                let len = 1 + rng.below(64.min(d.len() - at));
                d.drain(at..at + len);
            }
            _ => {
                for _ in 0..1 + rng.below(16) {
                    let i = rng.below(d.len());
                    d[i] = rng.next() as u8;
                }
            }
        }
    }
    d
}

/// Call `f` on `n` mutations of `seed`: no panic, within [`TIME_LIMIT`].
fn survive(what: &str, seed: &[u8], n: usize, mut f: impl FnMut(&[u8])) {
    let mut rng = Rng(0x5eed_0000 ^ seed.len() as u64 ^ what.len() as u64);
    for i in 0..n {
        let input = mutate(seed, &mut rng);
        let start = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| f(&input)));
        let took = start.elapsed();
        if result.is_err() || took > TIME_LIMIT {
            let dump = std::env::temp_dir().join(format!("stl-mutation-{what}-{i}.bin"));
            let _ = std::fs::write(&dump, &input);
            panic!("{what}, mutation {i}: {} (input saved to {})", if result.is_err() { "panicked" } else { "too slow" }, dump.display());
        }
    }
}

fn write_zip(members: &[(&str, &[u8])], method: zip::CompressionMethod) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default().compression_method(method);
    for (name, data) in members {
        z.start_file(*name, o).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn write_7z(dir: &Path, members: &[(&str, &[u8])]) -> Vec<u8> {
    let path = dir.join("seed.7z");
    let mut w = sevenz_rust2::ArchiveWriter::create(&path).unwrap();
    for (name, data) in members {
        w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(std::io::Cursor::new(data.to_vec()))).unwrap();
    }
    w.finish().unwrap();
    std::fs::read(&path).unwrap()
}

fn vint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

/// A RAR5 block: CRC32, size, then `body` (type, flags, …).
fn rar5_block(body: &[u8]) -> Vec<u8> {
    let mut sized = Vec::new();
    vint(body.len() as u64, &mut sized);
    sized.extend_from_slice(body);
    let mut out = crc32fast::hash(&sized).to_le_bytes().to_vec();
    out.extend(sized);
    out
}

/// A RAR5 archive of stored files (no RAR writer exists to make one).
fn write_rar5(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = b"Rar!\x1a\x07\x01\x00".to_vec();
    let mut main = Vec::new();
    for v in [1, 0, 0] {
        vint(v, &mut main); // type main, no header flags, no archive flags
    }
    out.extend(rar5_block(&main));
    for (name, data) in members {
        let mut b = Vec::new();
        vint(2, &mut b); // file header
        vint(0x02, &mut b); // a data area follows
        vint(data.len() as u64, &mut b);
        vint(0x04, &mut b); // file flags: CRC32 present
        vint(data.len() as u64, &mut b);
        vint(0x20, &mut b); // attributes
        b.extend_from_slice(&crc32fast::hash(data).to_le_bytes());
        vint(0, &mut b); // stored, version 0
        vint(0, &mut b); // Windows
        vint(name.len() as u64, &mut b);
        b.extend_from_slice(name.as_bytes());
        out.extend(rar5_block(&b));
        out.extend_from_slice(data);
    }
    let mut end = Vec::new();
    for v in [5, 0, 0] {
        vint(v, &mut end);
    }
    out.extend(rar5_block(&end));
    out
}

fn members() -> Vec<(&'static str, Vec<u8>)> {
    let stl = b"solid cube\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid\n".repeat(8);
    vec![
        ("Knight/knight.stl", stl),
        ("Knight/info.json", br#"{"title": "Knight", "creator": "Ann", "tags": ["knight"]}"#.to_vec()),
        ("Knight/empty.txt", Vec::new()),
        ("Knight/notes.txt", b"supported, 32mm".repeat(20)),
    ]
}

/// Every reader of an archive file: the catalog, the fingerprint, the members.
fn read_archive(dir: &Path, ext: &str, data: &[u8]) {
    let path = dir.join(format!("m.{ext}"));
    std::fs::write(&path, data).unwrap();
    if let Ok(list) = archive::list_members(&path) {
        let _ = archive::fingerprint_of(&list);
        let names: Vec<String> = list.into_iter().map(|m| m.name).take(50).collect();
        let _ = archive::read_members(&path, &names);
    }
    let _ = archive::fingerprint(&path);
}

#[test]
fn archive_readers_survive_mutations() {
    let dir = tempfile::tempdir().unwrap();
    let owned = members();
    let m: Vec<(&str, &[u8])> = owned.iter().map(|(n, d)| (*n, d.as_slice())).collect();
    let seeds: Vec<(&str, &str, Vec<u8>)> = vec![
        ("zip-stored", "zip", write_zip(&m, zip::CompressionMethod::Stored)),
        ("zip-deflated", "zip", write_zip(&m, zip::CompressionMethod::Deflated)),
        ("7z", "7z", write_7z(dir.path(), &m)),
        ("rar5", "rar", write_rar5(&m)),
    ];
    for (what, ext, seed) in &seeds {
        // The seed itself is read whole: mutations start from a valid archive.
        let path = dir.path().join(format!("seed-check.{ext}"));
        std::fs::write(&path, seed).unwrap();
        let list = archive::list_members(&path).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert_eq!(list.len(), m.len(), "{what}");
        if *ext != "rar" {
            let read = archive::read_members(&path, &list.iter().map(|x| x.name.clone()).collect::<Vec<_>>()).unwrap();
            assert_eq!(read.len(), 3, "{what}: the members with bytes");
        }
        survive(what, seed, iterations(150), |d| read_archive(dir.path(), ext, d));
    }
}

/// The child process of the AVIF mutations: decodes the picture `STL_MUTATION_AVIF` names
/// here, as a server's helper does, and leaves the answer beside it. Does nothing in a
/// normal test run.
#[test]
fn avif_child() {
    let Ok(path) = std::env::var("STL_MUTATION_AVIF") else { return };
    let data = std::fs::read(&path).unwrap();
    match stl_core::avif::decode_here(&data) {
        Ok((w, h, rgb)) => {
            let mut out = w.to_le_bytes().to_vec();
            out.extend(h.to_le_bytes());
            out.extend(rgb);
            std::fs::write(format!("{path}.out"), out).unwrap();
            std::process::exit(0);
        }
        Err(_) => std::process::exit(2),
    }
}

/// Pictures that made the decoder abort (it then stays in its child).
static ABORTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// AVIF decoded in a child process (this test program, [`avif_child`]), as the server does:
/// `rav1d` aborts its process on some damaged pictures. Those are saved for a look.
fn decode_in_child(data: &[u8]) -> Result<(u32, u32, Vec<u8>), stl_core::avif::Error> {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.avif");
    std::fs::write(&input, data).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "avif_child", "--test-threads", "1"])
        .env("STL_MUTATION_AVIF", &input)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    match status.code() {
        Some(0) => {
            let out = std::fs::read(input.with_extension("avif.out")).unwrap();
            let w = u32::from_le_bytes(out[0..4].try_into().unwrap());
            let h = u32::from_le_bytes(out[4..8].try_into().unwrap());
            Ok((w, h, out[8..].to_vec()))
        }
        Some(2) => Err(stl_core::avif::Error::Decode("damaged".into())),
        _ => {
            let n = ABORTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let _ = std::fs::write(std::env::temp_dir().join(format!("stl-avif-abort-{n}.avif")), data);
            Err(stl_core::avif::Error::Decode("the decoder aborted".into()))
        }
    }
}

#[test]
fn thumbnail_decoders_survive_mutations() {
    stl_core::avif::decode_with(decode_in_child);
    let img = image::RgbImage::from_fn(48, 32, |x, y| image::Rgb([(x * 5) as u8, (y * 7) as u8, ((x + y) * 3) as u8]));
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let jpeg = thumbnail::make_thumbnail(&png, 48, false).unwrap();
    let mut gif = Vec::new();
    {
        let mut enc = image::codecs::gif::GifEncoder::new(&mut gif);
        let frame = |shift: u8| {
            image::Frame::new(image::RgbaImage::from_fn(24, 16, |x, y| image::Rgba([(x as u8).wrapping_mul(9) ^ shift, y as u8 * 11, shift, 255])))
        };
        enc.encode_frames([frame(0), frame(80)]).unwrap();
    }
    let avif = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/quads_420.avif")).unwrap();
    for (what, seed, n) in [("jpeg", &jpeg, 150), ("png", &png, 150), ("gif", &gif, 150), ("avif", &avif, 150)] {
        assert!(thumbnail::make_thumbnail(seed, 32, true).is_ok(), "{what} seed");
        survive(what, seed, iterations(n), |d| {
            let _ = thumbnail::make_thumbnail(d, 32, true);
        });
    }
    let aborts = ABORTS.load(std::sync::atomic::Ordering::Relaxed);
    if aborts > 0 {
        eprintln!("{aborts} AVIF picture(s) made the decoder abort its (child) process: saved as stl-avif-abort-*.avif in {}", std::env::temp_dir().display());
    }
}

#[test]
fn drawn_models_survive_mutations() {
    // Two dozen triangles, as a binary STL and as text.
    let corners: Vec<[f32; 3]> = (0..72u32).map(|i| [i * 7 % 11, i * 5 % 13, i * 3 % 7].map(|v| v as f32 * 2.5 - 9.0)).collect();
    let (mut binary, mut text) = (vec![0; 80], String::from("solid m\n"));
    binary.extend((corners.len() as u32 / 3).to_le_bytes());
    for triangle in corners.chunks(3) {
        binary.extend([0; 12]);
        text.push_str("facet normal 0 0 1\nouter loop\n");
        for [x, y, z] in triangle {
            binary.extend([x, y, z].into_iter().flat_map(|v| v.to_le_bytes()));
            text.push_str(&format!("vertex {x} {y} {z}\n"));
        }
        binary.extend([0; 2]);
        text.push_str("endloop\nendfacet\n");
    }
    text.push_str("endsolid m\n");
    for (what, seed) in [("binary-stl", binary.as_slice()), ("text-stl", text.as_bytes())] {
        assert!(render::picture_of("m.stl", seed.to_vec(), 64).is_some(), "{what} seed");
        survive(what, seed, iterations(200), |d| {
            let _ = render::picture_of("m.stl", d.to_vec(), 64);
        });
    }
}

#[test]
fn sidecar_reader_survives_mutations() {
    let dir = tempfile::tempdir().unwrap();
    let json = br#"{"version": 2, "models": [{"archive": "a.zip", "title": "Knight", "tags": ["knight"], "images": ["thumbnails/1.jpg"]}]}"#;
    let img = image::RgbImage::from_pixel(8, 8, image::Rgb([200, 10, 10]));
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let jpeg = thumbnail::make_thumbnail(&png, 8, false).unwrap();
    let seed = write_7z(dir.path(), &[("metadata.json", json), ("thumbnails/1.jpg", &jpeg)]);
    let folder = dir.path().join("lib");
    std::fs::create_dir_all(&folder).unwrap();
    let sidecar = folder.join(stl_core::storage::sidecar::METADATA_FILENAME);
    survive("sidecar", &seed, iterations(100), |d| {
        std::fs::write(&sidecar, d).unwrap();
        let _ = stl_core::storage::sidecar::read(&folder.to_string_lossy());
    });
}

#[test]
fn web_pages_and_path_patterns_survive_mutations() {
    let page = r#"<html><head><meta property="og:title" content="Knight"><meta property="og:image" content="/a.jpg">
        <script type="application/ld+json">{"@graph":[{"@type":"Product","name":"Knight","image":[{"url":"b.png"}],
        "brand":{"name":"Ann"},"keywords":["a","b"]}]}</script></head><body><h1 class="t0">Knight</h1>
        <div data-controller="picker slides"><button><source srcset="https://x/a.webp 1x, b 2x"></button></div>
        <a rel="tag">knight</a><p class="cloudTags">a, b</p></body></html>"#;
    for url in ["https://cults3d.com/en/x", "https://www.gambody.com/x", "https://www.cgtrader.com/x", "https://example.org/x"] {
        survive("webpage", page.as_bytes(), iterations(100), |d| {
            let _ = webpage::read(url, &String::from_utf8_lossy(d));
        });
    }
    let pattern = "{creator}/{release_year}-{release_month} {collection}/{title} ({scale}).zip";
    let path = "Ann/2024-05 Heroes/Knight (32mm).zip";
    survive("path pattern", pattern.as_bytes(), iterations(200), |d| {
        let p = String::from_utf8_lossy(d);
        let _ = path_pattern::compile(&p);
        let _ = path_pattern::parse_path(&p, path);
    });
    survive("parsed path", path.as_bytes(), iterations(200), |d| {
        let _ = path_pattern::parse_path(pattern, &String::from_utf8_lossy(d));
    });
}
