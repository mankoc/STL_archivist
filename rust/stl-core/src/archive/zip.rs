//! ZIP catalog reader: a line-by-line port of CPython 3.14's `zipfile`
//! (`_EndRecData`, `_EndRecData64`, `_RealGetContents`, `ZipInfo._decodeExtra`,
//! `_sanitize_filename`), restricted to what the catalog needs.
//!
//! Member names decide the archive fingerprint, so every rule that changes a
//! name is reproduced, with the Windows behaviour of `os.sep`. Where CPython
//! would raise, this returns an error; so does anything it would accept silently
//! but that looks damaged (short reads).

use std::collections::HashSet;
use std::io::{Read as _, Write};
use std::path::Path;

use super::{edit, format_err, ArchiveError, ArchiveMember};
use crate::reads::Source;

const SIZE_END_CENT_DIR: u64 = 22;
const SIZE_END_CENT_DIR64_LOCATOR: u64 = 20;
const SIZE_END_CENT_DIR64: u64 = 56;
const SIZE_CENTRAL_DIR: usize = 46;
const ZIP_MAX_COMMENT: u64 = (1 << 16) - 1;
const MAX_EXTRACT_VERSION: u8 = 63;
const MASK_UTF_FILENAME: u16 = 1 << 11;

const END_ARCHIVE: &[u8; 4] = b"PK\x05\x06";
const END_ARCHIVE64_LOCATOR: &[u8; 4] = b"PK\x06\x07";
const END_ARCHIVE64: &[u8; 4] = b"PK\x06\x06";
const CENTRAL_DIR: &[u8; 4] = b"PK\x01\x02";

fn u16le(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn u64le(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// The fields of the end-of-central-directory record the catalog needs.
struct EndRec {
    size_cd: u64,
    offset_cd: u64,
    /// File offset of the (ZIP64) end record; `_ECD_LOCATION`.
    location: u64,
    /// File offset of the end record itself, which the archive's comment follows.
    end: u64,
}

/// `_EndRecData`: locate the end record (no comment first, then search the last 64 KiB).
fn end_rec(f: &mut Source) -> Result<EndRec, ArchiveError> {
    let filesize = f.size();
    if filesize < SIZE_END_CENT_DIR {
        return Err(format_err("File is not a zip file"));
    }
    let data = f.at(filesize - SIZE_END_CENT_DIR, SIZE_END_CENT_DIR)?;
    if data.len() == SIZE_END_CENT_DIR as usize && &data[0..4] == END_ARCHIVE && data[20..22] == [0, 0] {
        let rec = parse_end_rec(data, filesize - SIZE_END_CENT_DIR);
        return end_rec64(f, filesize - SIZE_END_CENT_DIR, rec);
    }
    let max_comment_start = filesize.saturating_sub(ZIP_MAX_COMMENT + SIZE_END_CENT_DIR);
    let data = f.at(max_comment_start, ZIP_MAX_COMMENT + SIZE_END_CENT_DIR)?;
    let start = data
        .windows(4)
        .rposition(|w| w == END_ARCHIVE)
        .ok_or_else(|| format_err("File is not a zip file"))?;
    let rec = data.get(start..start + SIZE_END_CENT_DIR as usize)
        .ok_or_else(|| format_err("File is not a zip file"))?;
    let rec = parse_end_rec(rec, max_comment_start + start as u64);
    end_rec64(f, max_comment_start + start as u64, rec)
}

fn parse_end_rec(d: &[u8], location: u64) -> EndRec {
    EndRec {
        size_cd: u32le(d, 12) as u64,
        offset_cd: u32le(d, 16) as u64,
        location,
        end: location,
    }
}

/// `_EndRecData64`: apply the ZIP64 end record when a locator precedes the end record.
fn end_rec64(f: &mut Source, offset: u64, rec: EndRec) -> Result<EndRec, ArchiveError> {
    let Some(mut offset) = offset.checked_sub(SIZE_END_CENT_DIR64_LOCATOR) else {
        return Ok(rec);
    };
    let data = f.at(offset, SIZE_END_CENT_DIR64_LOCATOR)?;
    if data.len() != SIZE_END_CENT_DIR64_LOCATOR as usize {
        return Err(format_err("Unknown I/O error"));
    }
    if &data[0..4] != END_ARCHIVE64_LOCATOR {
        return Ok(rec);
    }
    let diskno = u32le(data, 4);
    let reloff = u64le(data, 8);
    let disks = u32le(data, 16);
    if diskno != 0 || disks > 1 {
        return Err(ArchiveError::Unsupported("multi-disk zip".into()));
    }
    offset = offset
        .checked_sub(SIZE_END_CENT_DIR64)
        .ok_or_else(|| format_err("Corrupt zip64 end of central directory locator"))?;
    if reloff > offset {
        return Err(format_err("Corrupt zip64 end of central directory locator"));
    }
    let mut extrasz = offset - reloff;
    let mut data = f.at(reloff, SIZE_END_CENT_DIR64)?;
    if data.len() != SIZE_END_CENT_DIR64 as usize {
        return Err(format_err("Unknown I/O error"));
    }
    if &data[0..4] != END_ARCHIVE64 && reloff != offset {
        extrasz = 0;
        data = f.at(offset, SIZE_END_CENT_DIR64)?;
        if data.len() != SIZE_END_CENT_DIR64 as usize {
            return Err(format_err("Unknown I/O error"));
        }
    }
    if &data[0..4] != END_ARCHIVE64 {
        return Err(format_err("Zip64 end of central directory record not found"));
    }
    let sz = u64le(data, 4);
    let dirsize = u64le(data, 40);
    let diroffset = u64le(data, 48);
    if diroffset.checked_add(dirsize) != Some(reloff)
        || sz.checked_add(12) != Some(SIZE_END_CENT_DIR64 + extrasz)
    {
        return Err(format_err("Corrupt zip64 end of central directory record"));
    }
    Ok(EndRec { size_cd: dirsize, offset_cd: diroffset, location: offset - extrasz, end: rec.end })
}

/// `bytes.decode('cp437')`.
fn decode_cp437(b: &[u8]) -> String {
    b.iter()
        .map(|&c| if c < 0x80 { c as char } else { CP437_HIGH[(c - 0x80) as usize] })
        .collect()
}

/// `_sanitize_filename` with Windows `os.sep`: cut at the first NUL, `\` → `/`.
fn sanitize(name: String) -> String {
    let name = match name.find('\0') {
        Some(i) => name[..i].to_string(),
        None => name,
    };
    if cfg!(windows) && name.contains('\\') { name.replace('\\', "/") } else { name }
}

/// A central-directory entry with what extraction needs.
struct Entry {
    member: ArchiveMember,
    raw_name: Vec<u8>,
    flags: u16,
    method: u16,
    compress_size: u64,
    /// Absolute offset of the local header (`header_offset + concat`).
    header_offset: u64,
    /// `_end_offset`: where the next entry (or the central directory) starts.
    end_offset: u64,
    /// Where its record lies in the central directory.
    record: std::ops::Range<usize>,
    /// Where in the record the header offset is when the ZIP64 field has it.
    offset64: Option<usize>,
}

/// The central directory as it is in the file.
struct Directory {
    entries: Vec<Entry>,
    start: u64,
    size: u64,
    end: u64,
}

/// The members of the central directory, in its order.
pub(super) fn list_members(path: &Path) -> Result<Vec<ArchiveMember>, ArchiveError> {
    Ok(entries(&mut Source::open(path)?)?.into_iter().map(|e| e.member).collect())
}

/// Decompress the named members: `ZipFile.read(name)` semantics for each.
///
/// `NameToInfo` keeps the last entry of a duplicated name, and so does this.
/// A member that `zipfile` would fail to read (header name mismatch,
/// overlapped entries, bad CRC) is left out, as `read_batch` does. So are
/// encrypted members and methods other than stored/deflate, unless nothing
/// else was read: then the call fails, as "no data" would be a different answer.
pub(super) fn read_members(
    path: &Path,
    wanted: &[String],
    budget: super::ReadBudget,
) -> Result<Vec<(String, Vec<u8>)>, ArchiveError> {
    read_from(&mut Source::open(path)?, wanted, budget)
}

fn read_from(f: &mut Source, wanted: &[String], mut budget: super::ReadBudget) -> Result<Vec<(String, Vec<u8>)>, ArchiveError> {
    let entries = entries(f)?;
    let mut by_name = std::collections::HashMap::new();
    for e in &entries {
        by_name.insert(e.member.name.as_str(), e);
    }
    let mut to_read: Vec<(&String, &Entry)> = Vec::new();
    let mut skipped = None;
    for name in wanted {
        let Some(&e) = by_name.get(name.as_str()) else { continue };
        // Encrypted (bit 0), compressed patched data (5), strong encryption (6).
        if e.flags & 0b110_0001 != 0 {
            skipped = Some("encrypted or patched zip member".to_string());
        } else if e.method != 0 && e.method != 8 {
            skipped = Some(format!("zip compression method {}", e.method));
        } else if !budget.take(e.member.size.unwrap_or(0)) {
            skipped = Some(super::OVER_READ_LIMIT.to_string());
        } else {
            to_read.push((name, e));
        }
    }
    // Read as they lie in the file, given back as they were asked for.
    let mut order: Vec<usize> = (0..to_read.len()).collect();
    order.sort_by_key(|&k| to_read[k].1.header_offset);
    f.expect(to_read.iter().map(|(_, e)| (e.header_offset, e.end_offset)).collect());
    let mut read = vec![Vec::new(); to_read.len()];
    for k in order {
        match read_entry(f, to_read[k].1) {
            Ok(data) => read[k] = data.unwrap_or_default(),
            // This member only: the archive's other members are still read.
            Err(ArchiveError::Unsupported(why)) => skipped = Some(why),
            Err(err) => return Err(err),
        }
    }
    let out: Vec<_> = to_read.iter().zip(read).filter(|(_, d)| !d.is_empty()).map(|((name, _), d)| ((*name).clone(), d)).collect();
    match skipped {
        Some(why) if out.is_empty() => Err(ArchiveError::Unsupported(why)),
        _ => Ok(out),
    }
}

/// One member's bytes, or `None` where `ZipFile.open`/`read` would raise.
fn read_entry(f: &mut Source, e: &Entry) -> Result<Option<Vec<u8>>, ArchiveError> {
    let hdr = f.at(e.header_offset, 30)?;
    if hdr.len() != 30 || &hdr[0..4] != b"PK\x03\x04" {
        return Ok(None); // "Truncated file header" / "Bad magic number for file header"
    }
    let flags = u16le(hdr, 6);
    let name_len = u16le(hdr, 26) as u64;
    let extra_len = u16le(hdr, 28) as u64;
    let local_name = f.at(e.header_offset + 30, name_len)?;
    if local_name != e.raw_name || (flags ^ e.flags) & MASK_UTF_FILENAME != 0 {
        // zipfile compares the *decoded* names: not read here (this member only).
        return Err(ArchiveError::Unsupported("local header name differs".into()));
    }
    let data_start = e.header_offset.saturating_add(30 + name_len + extra_len);
    if data_start.saturating_add(e.compress_size) > e.end_offset && e.end_offset != e.header_offset {
        return Ok(None); // "Overlapped entries" (zip bomb guard; equal offsets only warn)
    }
    let short = |raw: &[u8]| raw.len() as u64 != e.compress_size;
    let data = if e.method == 0 {
        let raw = f.own(data_start, e.compress_size)?;
        if short(&raw) {
            return Ok(None);
        }
        raw
    } else {
        let raw = f.at(data_start, e.compress_size)?;
        let mut out = Vec::with_capacity(e.member.size.unwrap_or(0).min(1 << 26) as usize);
        // At most a byte past the declared size: enough to see it differs.
        let limit = e.member.size.unwrap_or(0).saturating_add(1);
        if short(raw) || flate2::read::DeflateDecoder::new(raw).take(limit).read_to_end(&mut out).is_err() {
            return Ok(None);
        }
        out
    };
    if Some(data.len() as u64) != e.member.size {
        // ZipExtFile truncates to file_size: not read here (this member only).
        return Err(ArchiveError::Unsupported("zip member size mismatch".into()));
    }
    if crc32fast::hash(&data) != e.member.crc {
        return Ok(None); // "Bad CRC-32"
    }
    Ok(Some(data))
}

fn entries(f: &mut Source) -> Result<Vec<Entry>, ArchiveError> {
    Ok(directory(f)?.entries)
}

fn directory(f: &mut Source) -> Result<Directory, ArchiveError> {
    let rec = end_rec(f)?;

    // `_handle_prepended_data`: concat is non-zero when data precedes the zip.
    let concat = rec.location as i128 - rec.size_cd as i128 - rec.offset_cd as i128;
    let start_dir = rec.offset_cd as i128 + concat;
    if start_dir < 0 {
        return Err(format_err("Bad offset for central directory"));
    }
    let size_cd = usize::try_from(rec.size_cd).map_err(|_| format_err("central directory too large"))?;
    let cd = f.at(start_dir as u64, rec.size_cd)?;
    if cd.len() != size_cd {
        return Err(format_err("short central directory read")); // CPython reads short silently
    }

    let mut members: Vec<Entry> = Vec::new();
    let mut pos = 0usize;
    while pos < size_cd {
        let hdr = cd.get(pos..pos + SIZE_CENTRAL_DIR).ok_or_else(|| format_err("Truncated central directory"))?;
        if &hdr[0..4] != CENTRAL_DIR {
            return Err(format_err("Bad magic number for central directory"));
        }
        let extract_version = hdr[6];
        let flags = u16le(hdr, 8);
        let crc = u32le(hdr, 16);
        let method = u16le(hdr, 10);
        let mut file_size = u32le(hdr, 24) as u64;
        let mut compress_size = u32le(hdr, 20) as u64;
        let name_len = u16le(hdr, 28) as usize;
        let extra_len = u16le(hdr, 30) as usize;
        let comment_len = u16le(hdr, 32) as usize;
        let mut header_offset = u32le(hdr, 42) as u64;

        let p = pos + SIZE_CENTRAL_DIR;
        let raw_name = cd.get(p..p + name_len).ok_or_else(|| format_err("short name read"))?;
        let extra = cd.get(p + name_len..p + name_len + extra_len).ok_or_else(|| format_err("short extra read"))?;
        if cd.len() < p + name_len + extra_len + comment_len {
            return Err(format_err("short comment read"));
        }

        let name = if flags & MASK_UTF_FILENAME != 0 {
            std::str::from_utf8(raw_name).map_err(|_| format_err("invalid UTF-8 file name"))?.to_string()
        } else {
            decode_cp437(raw_name)
        };
        let mut name = sanitize(name);
        if extract_version > MAX_EXTRACT_VERSION {
            return Err(ArchiveError::Unsupported(format!("zip file version {}", extract_version as f32 / 10.0)));
        }

        // `_decodeExtra`
        let mut e = extra;
        let mut offset64 = None;
        while e.len() >= 4 {
            let tp = u16le(e, 0);
            let ln = u16le(e, 2) as usize;
            if ln + 4 > e.len() {
                return Err(format_err(format!("Corrupt extra field {tp:04x}")));
            }
            let data = &e[4..ln + 4];
            if tp == 0x0001 {
                let mut d = data;
                let mut take = |what: &str| -> Result<u64, ArchiveError> {
                    if d.len() < 8 {
                        return Err(format_err(format!("Corrupt zip64 extra field. {what} not found.")));
                    }
                    let v = u64le(d, 0);
                    d = &d[8..];
                    Ok(v)
                };
                if file_size == 0xFFFF_FFFF {
                    file_size = take("File size")?;
                }
                if compress_size == 0xFFFF_FFFF {
                    compress_size = take("Compress size")?;
                }
                if header_offset == 0xFFFF_FFFF {
                    header_offset = take("Header offset")?;
                    let left = d.len() + e.len() - (ln + 4);
                    offset64 = Some(SIZE_CENTRAL_DIR + name_len + extra_len - left - 8);
                }
            } else if tp == 0x7075 {
                if data.len() < 5 {
                    return Err(format_err("Corrupt unicode path extra field (0x7075)"));
                }
                let up_version = data[0];
                let up_name_crc = u32le(data, 1);
                if up_version == 1 && up_name_crc == crc32fast::hash(raw_name) {
                    let up = std::str::from_utf8(&data[5..])
                        .map_err(|_| format_err("Corrupt unicode path extra field (0x7075): invalid utf-8 bytes"))?;
                    if !up.is_empty() {
                        name = sanitize(up.to_string());
                    }
                }
            }
            e = &e[ln + 4..];
        }

        members.push(Entry {
            member: ArchiveMember { name, crc, size: Some(file_size) },
            raw_name: raw_name.to_vec(),
            flags,
            method,
            compress_size,
            header_offset: (header_offset as i128 + concat).max(0) as u64,
            end_offset: 0,
            record: pos..p + name_len + extra_len + comment_len,
            offset64,
        });
        pos = p + name_len + extra_len + comment_len;
    }

    // `_end_offset`: each entry ends where the next local header (by offset)
    // or the central directory starts.
    let mut order: Vec<usize> = (0..members.len()).collect();
    order.sort_by_key(|&k| members[k].header_offset); // stable, like Python's sorted
    let mut end_offset = start_dir as u64;
    for &k in order.iter().rev() {
        members[k].end_offset = end_offset;
        end_offset = members[k].header_offset;
    }
    Ok(Directory { entries: members, start: start_dir as u64, size: rec.size_cd, end: rec.end })
}

/// Write the archive to `out` without the members in `gone`: each other entry's bytes as they
/// are (names, times, packed data), and the directory's records with their new offsets.
pub(super) fn write_without<W: Write>(path: &Path, old: &mut edit::Old, gone: &HashSet<String>, mut out: W) -> Result<W, ArchiveError> {
    let mut f = Source::open(path)?;
    let dir = directory(&mut f)?;
    let records = f.own(dir.start, dir.size)?;
    let comment = f.own(dir.end + 20, 2 + ZIP_MAX_COMMENT)?;
    let mut order: Vec<usize> = (0..dir.entries.len()).collect();
    order.sort_by_key(|&k| dir.entries[k].header_offset);
    // What precedes the first entry (a self-extracting program) stays.
    let mut at = order.first().map_or(0, |&k| dir.entries[k].header_offset);
    edit::copy_range(old, 0, at, &mut out)?;
    let mut offsets = vec![0; dir.entries.len()];
    for k in order {
        let e = &dir.entries[k];
        if gone.contains(&e.member.name) {
            continue;
        }
        let hdr = f.at(e.header_offset, 30)?;
        let whole = hdr.len() == 30 && &hdr[0..4] == b"PK\x03\x04" && {
            let head = 30 + u16le(hdr, 26) as u64 + u16le(hdr, 28) as u64;
            e.header_offset.saturating_add(head).saturating_add(e.compress_size) <= e.end_offset
        };
        if !whole {
            return Err(format_err(format!("the entry of “{}” is damaged", e.member.name)));
        }
        offsets[k] = at;
        edit::copy_range(old, e.header_offset, e.end_offset, &mut out)?;
        at += e.end_offset - e.header_offset;
    }
    let (start, mut size, mut count) = (at, 0, 0u64);
    for (e, offset) in dir.entries.iter().zip(offsets).filter(|(e, _)| !gone.contains(&e.member.name)) {
        let mut record = records.get(e.record.clone()).ok_or_else(|| format_err("Truncated central directory"))?.to_vec();
        match e.offset64 {
            Some(p) => record[p..p + 8].copy_from_slice(&offset.to_le_bytes()),
            None => {
                let short = u32::try_from(offset).ok().filter(|&o| o != u32::MAX);
                let short = short.ok_or_else(|| ArchiveError::Unsupported("data before a zip archive of more than 4 GB".into()))?;
                record[42..46].copy_from_slice(&short.to_le_bytes());
            }
        }
        out.write_all(&record)?;
        size += record.len() as u64;
        count += 1;
    }
    write_end(&mut out, count, size, start, &comment)?;
    Ok(out)
}

/// The end record of `count` entries whose directory of `size` bytes begins at `start`, after a
/// ZIP64 one when they need it. `comment`: the archive's, with its length before it.
fn write_end(out: &mut impl Write, count: u64, size: u64, start: u64, comment: &[u8]) -> Result<(), ArchiveError> {
    let short = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
    let few = u16::try_from(count).unwrap_or(u16::MAX);
    if few == u16::MAX || short(size) == u32::MAX || short(start) == u32::MAX {
        out.write_all(END_ARCHIVE64)?;
        out.write_all(&(SIZE_END_CENT_DIR64 - 12).to_le_bytes())?;
        out.write_all(&[45, 0, 45, 0])?; // made by and needing version 4.5
        out.write_all(&[0; 8])?; // disks
        for v in [count, count, size, start] {
            out.write_all(&v.to_le_bytes())?;
        }
        out.write_all(END_ARCHIVE64_LOCATOR)?;
        out.write_all(&[0; 4])?;
        out.write_all(&(start + size).to_le_bytes())?;
        out.write_all(&1u32.to_le_bytes())?;
    }
    out.write_all(END_ARCHIVE)?;
    out.write_all(&[0; 4])?;
    out.write_all(&few.to_le_bytes())?;
    out.write_all(&few.to_le_bytes())?;
    out.write_all(&short(size).to_le_bytes())?;
    out.write_all(&short(start).to_le_bytes())?;
    let len = comment.get(..2).map_or(0, |b| u16le(b, 0) as usize);
    let text = comment.get(2..2 + len).unwrap_or_default();
    out.write_all(&(text.len() as u16).to_le_bytes())?;
    out.write_all(text)?;
    Ok(())
}

/// CP437 code points for bytes 0x80..=0xFF, generated from Python's `cp437` codec.
const CP437_HIGH: [char; 128] = [
    '\u{00c7}', '\u{00fc}', '\u{00e9}', '\u{00e2}', '\u{00e4}', '\u{00e0}', '\u{00e5}', '\u{00e7}',
    '\u{00ea}', '\u{00eb}', '\u{00e8}', '\u{00ef}', '\u{00ee}', '\u{00ec}', '\u{00c4}', '\u{00c5}',
    '\u{00c9}', '\u{00e6}', '\u{00c6}', '\u{00f4}', '\u{00f6}', '\u{00f2}', '\u{00fb}', '\u{00f9}',
    '\u{00ff}', '\u{00d6}', '\u{00dc}', '\u{00a2}', '\u{00a3}', '\u{00a5}', '\u{20a7}', '\u{0192}',
    '\u{00e1}', '\u{00ed}', '\u{00f3}', '\u{00fa}', '\u{00f1}', '\u{00d1}', '\u{00aa}', '\u{00ba}',
    '\u{00bf}', '\u{2310}', '\u{00ac}', '\u{00bd}', '\u{00bc}', '\u{00a1}', '\u{00ab}', '\u{00bb}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{2561}', '\u{2562}', '\u{2556}',
    '\u{2555}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255d}', '\u{255c}', '\u{255b}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252c}', '\u{251c}', '\u{2500}', '\u{253c}', '\u{255e}', '\u{255f}',
    '\u{255a}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256c}', '\u{2567}',
    '\u{2568}', '\u{2564}', '\u{2565}', '\u{2559}', '\u{2558}', '\u{2552}', '\u{2553}', '\u{256b}',
    '\u{256a}', '\u{2518}', '\u{250c}', '\u{2588}', '\u{2584}', '\u{258c}', '\u{2590}', '\u{2580}',
    '\u{03b1}', '\u{00df}', '\u{0393}', '\u{03c0}', '\u{03a3}', '\u{03c3}', '\u{00b5}', '\u{03c4}',
    '\u{03a6}', '\u{0398}', '\u{03a9}', '\u{03b4}', '\u{221e}', '\u{03c6}', '\u{03b5}', '\u{2229}',
    '\u{2261}', '\u{00b1}', '\u{2265}', '\u{2264}', '\u{2320}', '\u{2321}', '\u{00f7}', '\u{2248}',
    '\u{00b0}', '\u{2219}', '\u{00b7}', '\u{221a}', '\u{207f}', '\u{00b2}', '\u{25a0}', '\u{00a0}',
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::ReadBudget;
    use crate::reads::tests::{bytes, noise, requests, KB, MB};
    use std::io::Write;

    #[test]
    fn offsets_in_a_zip64_field_are_moved_there() {
        let dir = tempfile::tempdir().unwrap();
        let (path, dest) = (dir.path().join("a.zip"), dir.path().join("new"));
        let (mut out, mut records) = (Vec::new(), Vec::new());
        for (name, data) in [("a", b"aaaa"), ("b", b"bbbb")] {
            let at = out.len() as u64;
            // Version, flags, method, time, date; checksum, sizes, name length.
            let mut fields = [45u16, 0, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
            fields.extend(crc32fast::hash(data).to_le_bytes());
            fields.extend([4u32.to_le_bytes(), 4u32.to_le_bytes()].concat());
            fields.extend(1u16.to_le_bytes());
            out.extend([b"PK\x03\x04".as_slice(), &fields, &[0, 0], name.as_bytes(), data].concat());
            // An unknown extra field, then the ZIP64 one with the offset alone, then another.
            let extra = [&[9, 9, 1, 0, 5][..], &[1, 0, 8, 0], &at.to_le_bytes(), &[8, 8, 0, 0]].concat();
            let rest = [&(extra.len() as u16).to_le_bytes()[..], &[0; 10], &u32::MAX.to_le_bytes(), name.as_bytes(), &extra].concat();
            records.extend([CENTRAL_DIR.as_slice(), &[45, 0], &fields, &rest].concat());
        }
        let start = out.len() as u64;
        out.extend(&records);
        write_end(&mut out, 2, records.len() as u64, start, &[]).unwrap();
        std::fs::write(&path, out).unwrap();
        edit::remove_members(&path, &["a".into()], &dest, &crate::control::Control::new()).unwrap();
        let read = read_from(&mut Source::open(&dest).unwrap(), &["b".into()], ReadBudget(u64::MAX)).unwrap();
        assert_eq!(read, [("b".to_string(), b"bbbb".to_vec())]);
    }

    /// A ZIP archive of `members`, stored where the name begins with "s". Each local header takes `align`
    /// bytes, padded with an extra field that the catalog does not have.
    fn write_zip(path: &Path, members: &[(&str, Vec<u8>)], align: u16) {
        let mut z = ::zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, data) in members {
            let how = if name.starts_with('s') { ::zip::CompressionMethod::Stored } else { ::zip::CompressionMethod::Deflated };
            z.start_file(*name, ::zip::write::SimpleFileOptions::default().compression_method(how).with_alignment(align)).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }

    fn read(f: &mut Source, names: &[&str]) -> Vec<(String, Vec<u8>)> {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        read_from(f, &names, ReadBudget(u64::MAX)).unwrap()
    }

    #[test]
    fn members_are_read_in_few_requests_and_given_back_as_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.zip");
        let members = [
            ("stored a.jpg", noise(1, 300_000)),
            ("b.jpg", noise(2, 200_000)),
            ("small.txt", b"Title: x".to_vec()),
            ("model.stl", noise(3, 1_000_000)),
            ("c.jpg", noise(4, 500_000)),
            ("stored large.png", noise(5, 9 << 20)),
            ("large.png", noise(6, 9 << 20)),
            ("d.jpg", noise(7, 100_000)),
            ("rest.stl", noise(8, 200_000)),
        ];
        for align in [1, 4096] {
            write_zip(&path, &members, align);
            let of = |name: &str| members.iter().find(|(n, _)| *n == name).map(|(n, d)| (n.to_string(), d.clone())).unwrap();
            let mut f = Source::open(&path).unwrap();
            let names = ["c.jpg", "stored a.jpg", "not there", "small.txt", "b.jpg", "d.jpg"];
            let there = read(&mut f, &names);
            assert!(there == names.iter().filter(|n| **n != "not there").map(|n| of(n)).collect::<Vec<_>>(), "in the order asked for");
            assert_eq!(requests(&f), 4, "the catalog, the first three together, and two that lie apart");
            assert!(bytes(&f) < 1300 * KB, "and not what lies between: {}", bytes(&f));

            // Larger than one request's worth: with its header first, and then at once.
            let mut f = Source::open(&path).unwrap();
            assert!(read(&mut f, &["large.png", "stored large.png"]) == [of("large.png"), of("stored large.png")]);
            assert_eq!(requests(&f), 5);
            assert!(bytes(&f) < 19 * MB);
        }

        // An archive smaller than what is read of its end: one request.
        write_zip(&path, &members[1..2].iter().map(|(n, d)| (*n, d[..90_000].to_vec())).collect::<Vec<_>>(), 1);
        let mut f = Source::open(&path).unwrap();
        assert_eq!(read(&mut f, &["b.jpg"])[0].1.len(), 90_000);
        assert_eq!(requests(&f), 1);
    }

    #[test]
    fn a_damaged_member_costs_nothing_but_itself() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.zip");
        let members = [("stored a.jpg", noise(1, 5000)), ("stored b.jpg", noise(2, 5000)), ("c.jpg", noise(3, 5000)), ("d.jpg", noise(4, 5000))];
        write_zip(&path, &members, 1);
        let mut data = std::fs::read(&path).unwrap();
        let name_at = data.windows(12).position(|w| w == b"stored b.jpg").unwrap();
        data[name_at + 1000] ^= 1; // its data
        let name_at = data.windows(5).position(|w| w == b"c.jpg").unwrap();
        data[name_at] = b'x'; // in its local header
        std::fs::write(&path, &data).unwrap();
        let mut f = Source::open(&path).unwrap();
        assert!(read(&mut f, &["d.jpg", "c.jpg", "stored b.jpg", "stored a.jpg"]) == [("d.jpg".to_string(), noise(4, 5000)), ("stored a.jpg".to_string(), noise(1, 5000))]);
        let c = ["c.jpg".to_string()];
        assert!(matches!(read_members(&path, &c, ReadBudget(u64::MAX)), Err(ArchiveError::Unsupported(_))), "with nothing else to give, it says why");
    }
}
