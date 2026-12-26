//! Pictures that slicer files carry, for archives with no images of their own: the
//! thumbnails a 3MF holds (`Metadata/thumbnail.png`, Bambu Studio's `Metadata/plate_1.png`, …),
//! the `; thumbnail begin` blocks PrusaSlicer, OrcaSlicer and SuperSlicer write into G-code
//! (base64 PNG, JPG or QOI), and the thumbnail blocks of binary G-code (`.bgcode`). Sliced
//! files are no printable files, but their pictures still show the model.

use std::io::{Cursor, Read};
use std::path::Path;

use base64::Engine;

use crate::archive::{self, ArchiveMember};
use crate::rules::MemberPath;

/// The largest slicer file read for its picture.
pub const SIZE_LIMIT: u64 = 64 * 1024 * 1024;
/// The largest picture taken from one.
const PICTURE_LIMIT: u64 = 16 * 1024 * 1024;
/// The largest picture decoded (pixels), against a header that lies.
const PIXEL_LIMIT: u64 = 16 * 1024 * 1024;
/// How many slicer files of an archive are tried.
const TRIES: usize = 3;

/// The suffixes of the files read for a picture.
pub const SUFFIXES: &[&str] = &[".3mf", ".gcode", ".gco", ".bgcode"];

/// Whether member `name` is a file a picture can be taken from.
pub fn is_source(name: &str) -> bool {
    SUFFIXES.contains(&MemberPath::new(name).suffix().to_lowercase().as_str())
}

/// SQL: the text expression `expr` names a file a picture was taken from.
pub fn source_sql(expr: &str) -> String {
    SUFFIXES.iter().map(|s| format!("lower({expr}) LIKE '%{s}'")).collect::<Vec<_>>().join(" OR ")
}

/// The largest picture in slicer file `name` (`data`), as PNG or JPEG.
pub fn picture(name: &str, data: &[u8]) -> Option<Vec<u8>> {
    match MemberPath::new(name).suffix().to_lowercase().as_str() {
        ".3mf" => from_3mf(data),
        ".bgcode" => from_bgcode(data),
        ".gcode" | ".gco" => from_gcode(data),
        _ => None,
    }
}

/// The picture of the first slicer files of an archive (catalog order, at most [`TRIES`],
/// each at most [`SIZE_LIMIT`]): `(member name, PNG or JPEG)`.
pub fn from_archive(path: &Path, members: &[ArchiveMember], unrar: &str) -> Option<(String, Vec<u8>)> {
    let sources = members.iter().filter(|m| is_source(&m.name) && m.size.is_some_and(|s| s <= SIZE_LIMIT)).take(TRIES);
    for m in sources {
        let Ok(read) = archive::read_members_with(path, std::slice::from_ref(&m.name), unrar) else { continue };
        let found = read.into_iter().find(|(n, _)| *n == m.name).and_then(|(n, data)| picture(&n, &data).map(|p| (n, p)));
        if found.is_some() {
            return found;
        }
    }
    None
}

/// A 3MF (a ZIP): its largest picture under `Metadata/` or named as a thumbnail, but not
/// Bambu Studio's `pick_*.png` (object masks, not pictures).
fn from_3mf(data: &[u8]) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).ok()?;
    let mut best: Option<(u64, usize)> = None;
    for i in 0..zip.len() {
        let Ok(entry) = zip.by_index_raw(i) else { continue };
        let name = entry.name().map(|n| n.to_lowercase()).unwrap_or_default();
        let file = name.rsplit('/').next().unwrap_or(&name);
        let picture = [".png", ".jpg", ".jpeg"].iter().any(|s| file.ends_with(s));
        let thumbnail = name.starts_with("metadata/") || name.contains("thumbnail");
        if picture && thumbnail && !file.starts_with("pick_") && entry.size() <= PICTURE_LIMIT && best.is_none_or(|(size, _)| entry.size() > size) {
            best = Some((entry.size(), i));
        }
    }
    let (_, i) = best?;
    let mut out = Vec::new();
    zip.by_index(i).ok()?.take(PICTURE_LIMIT).read_to_end(&mut out).ok()?;
    is_image(&out).then_some(out)
}

/// G-code: the largest `; thumbnail begin WxH len` block (also `thumbnail_JPG`, `thumbnail_QOI`)
/// of its comment header (reading stops at the first command).
fn from_gcode(data: &[u8]) -> Option<Vec<u8>> {
    let mut best: Option<(u64, Vec<u8>)> = None;
    let mut current: Option<(u64, String)> = None;
    for line in data.split(|&b| b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Some(comment) = line.strip_prefix(b";") else {
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            break; // the first command: the header is over
        };
        let text = String::from_utf8_lossy(comment);
        let text = text.trim();
        if let Some((_, base64)) = current.as_mut() {
            if text.starts_with("thumbnail") && text.ends_with(" end") {
                let (pixels, base64) = current.take()?;
                if let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(base64.as_bytes())
                    && best.as_ref().is_none_or(|(p, _)| pixels > *p)
                {
                    best = Some((pixels, raw));
                }
            } else if base64.len() as u64 <= PICTURE_LIMIT * 2 {
                base64.push_str(text);
            }
        } else if text.starts_with("thumbnail") && text.contains(" begin") {
            let size = text.split_whitespace().nth(2).unwrap_or("");
            let pixels = size.split_once('x').and_then(|(w, h)| Some(w.parse::<u64>().ok()? * h.parse::<u64>().ok()?)).unwrap_or(0);
            current = Some((pixels, String::new()));
        }
    }
    let (_, raw) = best?;
    usable(raw)
}

/// Binary G-code: its largest thumbnail block (type 5, stored uncompressed). The format: a
/// 10-byte header (`GCDE`, version, checksum type), then blocks of a header (type, compression,
/// sizes), parameters (a thumbnail's: format, width, height), data and an optional CRC32.
fn from_bgcode(data: &[u8]) -> Option<Vec<u8>> {
    let u16_at = |at: usize| data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let u32_at = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if data.get(..4) != Some(b"GCDE") {
        return None;
    }
    let checksum = if u16_at(8)? == 1 { 4 } else { 0 };
    let mut at = 10;
    let mut best: Option<(u64, &[u8])> = None;
    while at < data.len() {
        let (kind, compression, size) = (u16_at(at)?, u16_at(at + 2)?, u32_at(at + 4)? as usize);
        let (stored, header) = if compression == 0 { (size, 8) } else { (u32_at(at + 8)? as usize, 12) };
        let params = if kind == 5 { 6 } else { 2 };
        let start = at + header + params;
        let end = start.checked_add(stored)?;
        if kind == 1 {
            break; // G-code: the thumbnails come before it
        }
        if kind == 5 && compression == 0 {
            let pixels = u64::from(u16_at(at + header + 2)?) * u64::from(u16_at(at + header + 4)?);
            let block = data.get(start..end)?;
            if best.is_none_or(|(p, _)| pixels > p) {
                best = Some((pixels, block));
            }
        }
        at = end + checksum;
    }
    usable(best?.1.to_vec())
}

/// PNG and JPEG as they are; QOI made a PNG; anything else refused.
fn usable(raw: Vec<u8>) -> Option<Vec<u8>> {
    if raw.starts_with(b"qoif") {
        return qoi_to_png(&raw);
    }
    is_image(&raw).then_some(raw)
}

fn is_image(raw: &[u8]) -> bool {
    raw.starts_with(b"\x89PNG") || raw.starts_with(&[0xff, 0xd8, 0xff])
}

/// A QOI image (qoiformat.org) as a PNG.
fn qoi_to_png(raw: &[u8]) -> Option<Vec<u8>> {
    let header = raw.get(..14)?;
    let width = u32::from_be_bytes(header[4..8].try_into().ok()?);
    let height = u32::from_be_bytes(header[8..12].try_into().ok()?);
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > PIXEL_LIMIT {
        return None;
    }
    let mut out = Vec::with_capacity(pixels as usize * 4);
    let mut index = [[0u8; 4]; 64];
    let mut px = [0u8, 0, 0, 255];
    let mut at = 14;
    let mut run = 0u32;
    let hash = |p: [u8; 4]| (p[0] as usize * 3 + p[1] as usize * 5 + p[2] as usize * 7 + p[3] as usize * 11) % 64;
    for _ in 0..pixels {
        if run > 0 {
            run -= 1;
        } else {
            let b = *raw.get(at)?;
            at += 1;
            match b {
                0xfe => {
                    px[..3].copy_from_slice(raw.get(at..at + 3)?);
                    at += 3;
                }
                0xff => {
                    px.copy_from_slice(raw.get(at..at + 4)?);
                    at += 4;
                }
                _ => match b >> 6 {
                    0 => px = index[(b & 0x3f) as usize],
                    1 => {
                        px[0] = px[0].wrapping_add((b >> 4 & 3).wrapping_sub(2));
                        px[1] = px[1].wrapping_add((b >> 2 & 3).wrapping_sub(2));
                        px[2] = px[2].wrapping_add((b & 3).wrapping_sub(2));
                    }
                    2 => {
                        let next = *raw.get(at)?;
                        at += 1;
                        let dg = (b & 0x3f).wrapping_sub(32);
                        px[0] = px[0].wrapping_add(dg.wrapping_sub(8).wrapping_add(next >> 4));
                        px[1] = px[1].wrapping_add(dg);
                        px[2] = px[2].wrapping_add(dg.wrapping_sub(8).wrapping_add(next & 0x0f));
                    }
                    _ => run = u32::from(b & 0x3f),
                },
            }
            index[hash(px)] = px;
        }
        out.extend_from_slice(&px);
    }
    let image = image::RgbaImage::from_raw(width, height, out)?;
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(w, h, image::Rgb([200, 30, 30])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn size_of(picture: &[u8]) -> (u32, u32) {
        let img = image::load_from_memory(picture).unwrap();
        (img.width(), img.height())
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in entries {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn a_3mf_gives_its_largest_thumbnail() {
        let small = png(16, 16);
        let large = png(64, 64);
        let mask = png(128, 128);
        let model = zip_of(&[
            ("3D/3dmodel.model", b"<model/>"),
            ("Metadata/plate_1_small.png", &small),
            ("Metadata/plate_1.png", &large),
            ("Metadata/pick_1.png", &mask),
            ("textures/wood.png", &mask),
        ]);
        assert_eq!(size_of(&picture("Dragon.3MF", &model).unwrap()), (64, 64));
        assert_eq!(picture("x.3mf", &zip_of(&[("3D/3dmodel.model", b"<model/>")])), None, "no thumbnail");
        assert_eq!(picture("x.3mf", b"not a zip"), None);
    }

    #[test]
    fn gcode_gives_its_largest_thumbnail_block() {
        let b64 = |raw: &[u8]| base64::engine::general_purpose::STANDARD.encode(raw);
        let block = |kind: &str, w: u32, h: u32, raw: &[u8]| {
            let text = b64(raw);
            let lines: Vec<String> = text.as_bytes().chunks(78).map(|c| format!("; {}", String::from_utf8_lossy(c))).collect();
            format!("; {kind} begin {w}x{h} {}\r\n{}\r\n; {kind} end\r\n", text.len(), lines.join("\r\n"))
        };
        let qoi = {
            // 2×1: an RGB pixel, then a run of one.
            let mut q = b"qoif".to_vec();
            q.extend_from_slice(&2u32.to_be_bytes());
            q.extend_from_slice(&1u32.to_be_bytes());
            q.extend_from_slice(&[3, 0, 0xfe, 10, 20, 30, 0xc0]);
            q.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
            q
        };
        let gcode = format!(
            "; generated by PrusaSlicer\n\n{}{}{}; external perimeters extrusion width = 0.45mm\nM73 P0 R12\n; thumbnail begin 400x400 10\n; AAAA\n; thumbnail end\n",
            block("thumbnail", 16, 16, &png(16, 16)),
            block("thumbnail_JPG", 1, 1, b"\xff\xd8\xffjpeg"),
            block("thumbnail", 32, 24, &png(32, 24)),
        );
        assert_eq!(size_of(&picture("plate.gcode", gcode.as_bytes()).unwrap()), (32, 24), "the largest, before the first command");
        let only_qoi = block("thumbnail_QOI", 2, 1, &qoi);
        let decoded = image::load_from_memory(&picture("plate.gco", only_qoi.as_bytes()).unwrap()).unwrap().to_rgba8();
        assert_eq!((decoded.width(), decoded.height(), decoded.get_pixel(1, 0).0), (2, 1, [10, 20, 30, 255]));
        assert_eq!(picture("plate.gcode", b"G28\n; thumbnail begin 9x9 4\n"), None);
    }

    #[test]
    fn binary_gcode_gives_its_largest_thumbnail_block() {
        let block = |kind: u16, params: &[u8], data: &[u8]| {
            let mut b = Vec::new();
            b.extend_from_slice(&kind.to_le_bytes());
            b.extend_from_slice(&0u16.to_le_bytes());
            b.extend_from_slice(&(data.len() as u32).to_le_bytes());
            b.extend_from_slice(params);
            b.extend_from_slice(data);
            b.extend_from_slice(&[0; 4]); // CRC32 (not checked)
            b
        };
        let thumb = |w: u16, h: u16| [0u16, w, h].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        let mut file = b"GCDE".to_vec();
        file.extend_from_slice(&1u32.to_le_bytes());
        file.extend_from_slice(&1u16.to_le_bytes());
        file.extend(block(0, &[0, 0], b"Producer=PrusaSlicer"));
        file.extend(block(5, &thumb(16, 16), &png(16, 16)));
        file.extend(block(5, &thumb(48, 32), &png(48, 32)));
        file.extend(block(1, &[0, 0], b"G28"));
        file.extend(block(5, &thumb(99, 99), &png(99, 99)));
        assert_eq!(size_of(&picture("plate.bgcode", &file).unwrap()), (48, 32), "the largest before the G-code");
        assert_eq!(picture("plate.bgcode", b"GCDE\x01\x00\x00\x00\x01\x00\x05\x00"), None, "cut short");
    }

    #[test]
    fn sources_and_their_sql() {
        assert!(is_source("plates/Dragon.3MF") && is_source("a.bgcode") && is_source("a.gco"));
        assert!(!is_source("a.stl") && !is_source("a.png"));
        assert!(source_sql("i.filename").contains("lower(i.filename) LIKE '%.3mf'"));
    }
}
