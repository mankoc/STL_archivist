//! RAR catalog and member reads: a port of what `rarfile` (4.2) returns for
//! `RarFile(path).infolist()` and `RarFile.read(name)`.
//!
//! The catalog parses RAR 2.9 / 3 / 4 and RAR5 headers as `rarfile` does:
//! names decoded the same way (RAR3's compressed-Unicode names, then UTF-8,
//! UTF-16LE, cp1252), directories and old file versions dropped, and parsing
//! stopped where `rarfile` stops (a header CRC error, EOF, an unknown RAR5 block,
//! encrypted headers). Anything `rarfile` would treat differently or that this
//! port does not cover exactly — SFX archives, volumes, comments, malformed
//! headers — returns [`ArchiveError::Unsupported`].
//!
//! Member data comes from the UnRAR tool (`unrar p`), as `rarfile` gets it;
//! stored members are read directly. Data whose CRC does not match is left
//! out, as `rarfile`'s read raises for it.

use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use super::{ArchiveError, ArchiveMember, edit};
use crate::reads::Source;

const RAR3_ID: &[u8] = b"Rar!\x1a\x07\x00";
const RAR5_ID: &[u8] = b"Rar!\x1a\x07\x01\x00";

fn unsupported<T>(m: impl Into<String>) -> Result<T, ArchiveError> {
    Err(ArchiveError::Unsupported(m.into()))
}

/// One catalog entry with what a read needs.
#[derive(Debug, Clone)]
struct Entry {
    name: String,
    crc: u32,
    size: u64,
    data_offset: u64,
    compress_size: u64,
    stored: bool,
    password: bool,
    has_crc: bool,
    /// Unpacking it needs the files before it.
    solid: bool,
    /// Its data is another member's (a hard link, a file stored once for several).
    linked: bool,
}

#[derive(Default)]
struct Catalog {
    entries: Vec<Entry>,
    /// The archive's blocks, for writing it again: header and data of each, up to the end block.
    blocks: Vec<Block>,
    /// The blocks were read to the archive's end.
    whole: bool,
}

/// Where a block lies: its header from `start`, then its data to `end`.
struct Block {
    start: u64,
    end: u64,
    role: Role,
}

enum Role {
    /// The archive's own header, as it is in the file.
    Main(Vec<u8>),
    /// A file block: the member it describes (an index), if the catalog has it.
    File(Option<usize>),
    /// A sub-block or service block; `child`: of the file before it.
    Service { name: String, child: bool },
}

// ── decoding ─────────────────────────────────────────────────────────────────

/// `bytes.decode("utf-16le", "replace")`.
fn utf16le_replace(b: &[u8]) -> String {
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let mut s: String = char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')).collect();
    if b.len() % 2 == 1 {
        s.push('\u{FFFD}');
    }
    s
}

/// Strict UTF-16LE (`"utf-16le"` without errors), or `None`.
fn utf16le_strict(b: &[u8]) -> Option<String> {
    if b.len() % 2 == 1 {
        return None;
    }
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    char::decode_utf16(units).collect::<Result<String, _>>().ok()
}

/// `bytes.decode("windows-1252", "replace")`.
fn cp1252_replace(b: &[u8]) -> String {
    const HIGH: [u32; 32] = [
        0x20AC, 0xFFFD, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152,
        0xFFFD, 0x017D, 0xFFFD, 0xFFFD, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122,
        0x0161, 0x203A, 0x0153, 0xFFFD, 0x017E, 0x0178,
    ];
    b.iter()
        .map(|&c| match c {
            0x80..=0x9F => char::from_u32(HIGH[(c - 0x80) as usize]).unwrap_or('\u{FFFD}'),
            c => c as char,
        })
        .collect()
}

/// `RAR3Parser._decode`: UTF-8, then UTF-16LE, then cp1252 with replacement.
fn decode_name(b: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_string();
    }
    if let Some(s) = utf16le_strict(b) {
        return s;
    }
    cp1252_replace(b)
}

/// `UnicodeFilename(std_name, encdata).decode()` and its `failed` flag.
fn unicode_filename(std_name: &[u8], enc: &[u8]) -> (String, bool) {
    let mut failed = false;
    let mut encpos = 0usize;
    let mut pos = 0usize;
    let mut buf: Vec<u8> = Vec::new();
    let enc_byte = |encpos: &mut usize, failed: &mut bool| -> u8 {
        match enc.get(*encpos) {
            Some(&c) => {
                *encpos += 1;
                c
            }
            None => {
                *failed = true;
                0
            }
        }
    };
    let std_byte = |pos: usize, failed: &mut bool| -> u8 {
        match std_name.get(pos) {
            Some(&c) => c,
            None => {
                *failed = true;
                b'?'
            }
        }
    };
    let hi = enc_byte(&mut encpos, &mut failed);
    let mut flagbits = 0u32;
    let mut flags = 0u8;
    while encpos < enc.len() {
        if flagbits == 0 {
            flags = enc_byte(&mut encpos, &mut failed);
            flagbits = 8;
        }
        flagbits -= 2;
        let t = (flags >> flagbits) & 3;
        match t {
            0 => {
                let lo = enc_byte(&mut encpos, &mut failed);
                buf.extend([lo, 0]);
                pos += 1;
            }
            1 => {
                let lo = enc_byte(&mut encpos, &mut failed);
                buf.extend([lo, hi]);
                pos += 1;
            }
            2 => {
                let lo = enc_byte(&mut encpos, &mut failed);
                let h = enc_byte(&mut encpos, &mut failed);
                buf.extend([lo, h]);
                pos += 1;
            }
            _ => {
                let n = enc_byte(&mut encpos, &mut failed);
                if n & 0x80 != 0 {
                    let c = enc_byte(&mut encpos, &mut failed);
                    for _ in 0..((n & 0x7f) as usize + 2) {
                        let lo = std_byte(pos, &mut failed).wrapping_add(c);
                        buf.extend([lo, hi]);
                        pos += 1;
                    }
                } else {
                    for _ in 0..(n as usize + 2) {
                        let lo = std_byte(pos, &mut failed);
                        buf.extend([lo, 0]);
                        pos += 1;
                    }
                }
            }
        }
    }
    (utf16le_replace(&buf), failed)
}

// ── RAR3 ─────────────────────────────────────────────────────────────────────

fn le16(b: &[u8], p: usize) -> Option<u16> {
    b.get(p..p + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn le32(b: &[u8], p: usize) -> Option<u32> {
    b.get(p..p + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// `_parse_ext_time`'s end position, or `None` where `rarfile` would raise.
fn ext_time_end(data: &[u8], mut pos: usize, has_mtime: bool) -> Option<usize> {
    let mut flags = 0u16;
    if pos + 2 <= data.len() {
        flags = le16(data, pos)?;
        pos += 2;
    }
    for (k, shift) in [12u16, 8, 4, 0].into_iter().enumerate() {
        let flag = (flags >> shift) & 0xF;
        if flag & 8 != 0 {
            // mtime has a base time (the DOS time); the others load one.
            if !(k == 0 && has_mtime) {
                le32(data, pos)?;
                pos += 4;
            }
            let mut rem: u32 = 0;
            for _ in 0..(flag & 3) {
                rem = ((*data.get(pos)? as u32) << 16) | (rem >> 8);
                pos += 1;
            }
            if rem as u64 * 100 > 999_999_999 {
                return None; // nsdatetime rejects it: rarfile raises
            }
        }
    }
    Some(pos)
}

fn parse_rar3<R: Read + Seek>(f: &mut R) -> Result<Catalog, ArchiveError> {
    let mut cat = Catalog::default();
    f.seek(SeekFrom::Start(RAR3_ID.len() as u64))?;
    loop {
        let offset = f.stream_position()?;
        let mut base = [0u8; 7];
        let n = read_up_to(f, &mut base)?;
        if n == 0 {
            cat.whole = true;
            break; // clean EOF
        }
        if n < 7 {
            break; // "Unexpected EOF when reading header": rarfile stops
        }
        let header_crc = u16::from_le_bytes([base[0], base[1]]);
        let typ = base[2];
        let flags = u16::from_le_bytes([base[3], base[4]]);
        let size = u16::from_le_bytes([base[5], base[6]]) as usize;
        let mut hdata = base.to_vec();
        if size > 7 {
            let mut rest = vec![0u8; size - 7];
            let got = read_up_to(f, &mut rest)?;
            hdata.extend_from_slice(&rest[..got]);
        }
        let data_offset = offset + hdata.len() as u64;
        if hdata.len() != size {
            break; // unexpected EOF (or a size below the base header): rarfile stops
        }
        let mut pos = 7;
        let mut add_size = 0u64;
        if flags & 0x8000 != 0 {
            add_size = le32(&hdata, pos).ok_or_else(|| short("header"))? as u64;
            pos += 4;
        }
        let crc_pos;
        let mut entry: Option<Entry> = None;
        let mut service = None;
        match typ {
            0x72 => continue, // MARK
            0x73 => {
                // MAIN
                if flags & 0x0002 != 0 {
                    return unsupported("archive comment");
                }
                if flags & 0x0001 != 0 {
                    return unsupported("multi-volume archive");
                }
                pos += 6;
                if flags & 0x0200 != 0 {
                    pos += 1;
                }
                crc_pos = pos;
                if flags & 0x0080 != 0 {
                    // Encrypted headers and no password: rarfile stops here.
                    if crc_ok(&hdata, crc_pos, header_crc) {
                        break;
                    }
                }
            }
            0x74 | 0x7a => {
                if flags & 0x8000 == 0 {
                    return unsupported("file block without a data size");
                }
                let name;
                (crc_pos, add_size, name, entry) = rar3_file(&hdata, pos - 4, typ, flags, data_offset)?;
                service = (typ == 0x7a).then_some(name);
            }
            0x7b => {
                // ENDARC
                if flags & 0x0001 != 0 {
                    return unsupported("multi-volume archive");
                }
                cat.whole = true;
                break;
            }
            _ => return unsupported(format!("RAR3 block type {typ:#x}")),
        }
        if !crc_ok(&hdata, crc_pos, header_crc) {
            break; // header CRC error: rarfile stops parsing
        }
        let role = match service {
            Some(name) => Role::Service { child: name != "RR" && name != "AV", name },
            None if typ == 0x73 => Role::Main(hdata),
            None => Role::File(entry.is_some().then_some(cat.entries.len())),
        };
        cat.blocks.push(Block { start: offset, end: data_offset + add_size, role });
        cat.entries.extend(entry);
        if add_size > 0 {
            f.seek(SeekFrom::Start(data_offset + add_size))?;
        }
    }
    Ok(cat)
}

/// A block that ends before its fields do.
fn short(what: &str) -> ArchiveError {
    ArchiveError::Unsupported(format!("short {what}"))
}

/// A RAR3 file block (`0x74`) or sub-block (`0x7a`), whose fields start at `p`: where its
/// checksum ends, the size of the data after it, its name, and the member it describes (none for a
/// folder, an older version of a file and a sub-block).
fn rar3_file(hdata: &[u8], p: usize, typ: u8, flags: u16, data_offset: u64) -> Result<(usize, u64, String, Option<Entry>), ArchiveError> {
    let fld = hdata.get(p..p + 25).ok_or_else(|| short("file header"))?;
    let mut compress = u32::from_le_bytes([fld[0], fld[1], fld[2], fld[3]]) as u64;
    let mut file_size = u32::from_le_bytes([fld[4], fld[5], fld[6], fld[7]]) as u64;
    let host_os = fld[8];
    let crc = u32::from_le_bytes([fld[9], fld[10], fld[11], fld[12]]);
    let method = fld[18];
    let name_size = u16::from_le_bytes([fld[19], fld[20]]) as usize;
    let mode = u32::from_le_bytes([fld[21], fld[22], fld[23], fld[24]]);
    let mut q = p + 25;
    if flags & 0x0100 != 0 {
        // The high halves of the sizes.
        compress |= (le32(hdata, q).ok_or_else(|| short("header"))? as u64) << 32;
        file_size |= (le32(hdata, q + 4).ok_or_else(|| short("header"))? as u64) << 32;
        q += 8;
    }
    let raw = hdata.get(q..q + name_size).ok_or_else(|| short("name"))?;
    q += name_size;
    let name = rar3_name(raw, flags);
    if flags & 0x0400 != 0 {
        hdata.get(q..q + 8).ok_or_else(|| short("salt"))?;
        q += 8;
    }
    if flags & 0x1000 != 0 {
        q = ext_time_end(hdata, q, true).ok_or_else(|| short("ext time"))?;
    }
    if typ != 0x74 {
        if name == "CMT" {
            return unsupported("archive comment (sub-block)");
        }
        return Ok((hdata.len(), compress, name, None));
    }
    if flags & 0x0008 != 0 {
        return unsupported("file comment");
    }
    if flags & 0x0003 != 0 {
        return unsupported("split file (volumes)");
    }
    let symlink = host_os == 3 && mode & 0xF000 == 0xA000;
    let is_dir = !symlink && flags & 0x00E0 == 0x00E0;
    let old_version = flags & 0x0800 != 0;
    let entry = (!old_version && !is_dir).then(|| Entry {
        name: name.replace('\\', "/").trim_end_matches('/').to_string(),
        crc,
        size: file_size,
        data_offset,
        compress_size: compress,
        stored: method == 0x30,
        password: flags & 0x0004 != 0,
        has_crc: true,
        solid: flags & 0x0010 != 0,
        linked: false,
    });
    Ok((q, compress, name, entry))
}

/// The name in a RAR3 file block: two spellings of it when flag `0x0200` is set, a plain one
/// and the encoded Unicode one.
fn rar3_name(raw: &[u8], flags: u16) -> String {
    if flags & 0x0200 == 0 {
        return decode_name(raw);
    }
    let Some(nul) = raw.iter().position(|&b| b == 0) else { return String::from_utf8_lossy(raw).into_owned() };
    let (name, failed) = unicode_filename(&raw[..nul], &raw[nul + 1..]);
    if failed { decode_name(&raw[..nul]) } else { name }
}

fn crc_ok(hdata: &[u8], crc_pos: usize, expect: u16) -> bool {
    let end = crc_pos.min(hdata.len());
    if end < 2 {
        return false;
    }
    (crc32fast::hash(&hdata[2..end]) & 0xFFFF) as u16 == expect
}

fn read_up_to<R: Read>(f: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        let n = f.read(&mut buf[got..])?;
        if n == 0 {
            break;
        }
        got += n;
    }
    Ok(got)
}

// ── RAR5 ─────────────────────────────────────────────────────────────────────

fn vint(b: &[u8], mut pos: usize) -> Option<(u64, usize)> {
    let limit = (pos + 11).min(b.len());
    let mut res: u64 = 0;
    let mut ofs = 0u32;
    while pos < limit {
        let c = b[pos];
        if ofs < 64 {
            res = res.wrapping_add(((c & 0x7F) as u64) << ofs);
        }
        pos += 1;
        ofs += 7;
        if c < 0x80 {
            return Some((res, pos));
        }
    }
    None
}

fn bad<T>() -> Result<T, ArchiveError> {
    unsupported("malformed RAR5 header")
}

fn parse_rar5<R: Read + Seek>(f: &mut R) -> Result<Catalog, ArchiveError> {
    let mut cat = Catalog::default();
    f.seek(SeekFrom::Start(RAR5_ID.len() as u64))?;
    loop {
        let offset = f.stream_position()?;
        let mut start = vec![0u8; 5];
        let n = read_up_to(f, &mut start)?;
        if n < 5 {
            cat.whole = n == 0;
            break; // EOF (clean or not): rarfile stops
        }
        while start[start.len() - 1] & 0x80 != 0 {
            let mut b = [0u8; 1];
            if f.read(&mut b)? == 0 {
                return Ok(cat);
            }
            start.push(b[0]);
        }
        let header_crc = u32::from_le_bytes([start[0], start[1], start[2], start[3]]);
        let (hdrlen, p) = field(&start, 4)?;
        if hdrlen > 2 * 1024 * 1024 {
            break;
        }
        let header_size = p + hdrlen as usize;
        let mut hdata = start.clone();
        if header_size > hdata.len() {
            let mut rest = vec![0u8; header_size - hdata.len()];
            let got = read_up_to(f, &mut rest)?;
            hdata.extend_from_slice(&rest[..got]);
        }
        if hdata.len() != header_size {
            break;
        }
        let data_offset = f.stream_position()?;
        if crc32fast::hash(&hdata[4..]) != header_crc {
            break;
        }
        let (block_type, pos) = field(&hdata, p)?;
        let (block_flags, mut pos) = field(&hdata, pos)?;
        let mut extra_size = 0u64;
        let mut add_size = 0u64;
        if block_flags & 0x01 != 0 {
            let (v, q) = field(&hdata, pos)?;
            extra_size = v;
            pos = q;
        }
        if block_flags & 0x02 != 0 {
            let (v, q) = field(&hdata, pos)?;
            add_size = v;
            pos = q;
        }
        let role;
        match block_type {
            1 => {
                // MAIN
                let (main_flags, q) = field(&hdata, pos)?;
                if main_flags & 0x02 != 0 {
                    field(&hdata, q)?;
                }
                if main_flags & 0x03 != 0 {
                    return unsupported("multi-volume archive");
                }
                role = Role::Main(hdata);
            }
            2 | 3 => {
                let block = Rar5File { extra: extra_size > 0, split: block_flags & 0x18 != 0, service: block_type == 3, data_offset, size: add_size };
                let (name, entry) = rar5_file(&hdata, pos, block)?;
                role = if block_type == 3 {
                    Role::Service { name, child: block_flags & 0x20 != 0 }
                } else {
                    Role::File(entry.is_some().then_some(cat.entries.len()))
                };
                cat.entries.extend(entry);
            }
            4 => break, // encrypted headers, no password: rarfile stops
            5 => {
                let (endarc_flags, _) = field(&hdata, pos)?;
                if endarc_flags & 0x01 != 0 {
                    return unsupported("multi-volume archive");
                }
                cat.whole = true;
                break;
            }
            _ => break, // unknown block: rarfile treats it as the end
        }
        cat.blocks.push(Block { start: offset, end: data_offset.saturating_add(add_size), role });
        if add_size > 0 {
            f.seek(SeekFrom::Start(data_offset + add_size))?;
        }
    }
    Ok(cat)
}

/// [`vint`] in a header that must have it.
fn field(b: &[u8], pos: usize) -> Result<(u64, usize), ArchiveError> {
    vint(b, pos).map_or_else(bad, Ok)
}

/// What a RAR5 file (or service) block says before its own fields.
struct Rar5File {
    /// It has an extra area, after the name.
    extra: bool,
    /// It goes on from, or in, another volume.
    split: bool,
    /// A service block (a comment, …), not a member.
    service: bool,
    data_offset: u64,
    /// Of the data after the header.
    size: u64,
}

/// The name in a RAR5 file block, its fields starting at `pos`, and the member: none for a folder,
/// an older version of a file and a service block.
fn rar5_file(hdata: &[u8], pos: usize, block: Rar5File) -> Result<(String, Option<Entry>), ArchiveError> {
    let (file_flags, q) = field(hdata, pos)?;
    let (file_size, q) = field(hdata, q)?;
    let (_mode, mut q) = field(hdata, q)?;
    if file_flags & 0x02 != 0 {
        // The modification time.
        if le32(hdata, q).is_none() {
            return bad();
        }
        q += 4;
    }
    let mut crc = None;
    if file_flags & 0x04 != 0 {
        crc = le32(hdata, q);
        if crc.is_none() {
            return bad();
        }
        q += 4;
    }
    let (compr, q) = field(hdata, q)?;
    let (_os, q) = field(hdata, q)?;
    let (nlen, q) = field(hdata, q)?;
    let Some(raw) = hdata.get(q..q + nlen as usize) else { return bad() };
    let mut q = q + nlen as usize;
    let name = String::from_utf8_lossy(raw).trim_end_matches('/').to_string();
    let (mut version, mut redir, mut password, mut linked) = (false, false, false, false);
    while block.extra && q + 1 < hdata.len() {
        let (xsize, r) = field(hdata, q)?;
        let Some(xdata) = hdata.get(r..r + xsize as usize) else { return bad() };
        q = r + xsize as usize;
        let (xtype, x) = field(xdata, 0)?;
        match xtype {
            1 => password = true,
            4 => version = true,
            5 => {
                redir = true;
                linked = matches!(vint(xdata, x), Some((4 | 5, _)));
            }
            _ => {}
        }
        if !rar5_extra_ok(xtype, xdata) {
            return bad();
        }
    }
    if block.split {
        return unsupported("split file (volumes)");
    }
    if block.service {
        return if name == "CMT" { unsupported("archive comment") } else { Ok((name, None)) };
    }
    let is_dir = !redir && file_flags & 0x01 != 0;
    let entry = (!version && !is_dir).then(|| Entry {
        name: name.clone(),
        crc: crc.unwrap_or(0),
        size: file_size,
        data_offset: block.data_offset,
        compress_size: block.size,
        stored: (compr >> 7) & 7 == 0,
        password,
        has_crc: crc.is_some(),
        solid: compr & 0x40 != 0,
        linked,
    });
    Ok((name, entry))
}

/// Whether `rarfile` parses this file-extra record without raising.
fn rar5_extra_ok(xtype: u64, x: &[u8]) -> bool {
    let Some((_, mut p)) = vint(x, 0) else { return false };
    let take = |p: &mut usize, n: usize| -> bool {
        if *p + n > x.len() {
            return false;
        }
        *p += n;
        true
    };
    let vi = |p: &mut usize| -> Option<u64> {
        let (v, q) = vint(x, *p)?;
        *p = q;
        Some(v)
    };
    match xtype {
        1 => {
            // encryption: algo, flags, kdf byte, salt, iv, [check]
            let (Some(_), Some(flags)) = (vi(&mut p), vi(&mut p)) else { return false };
            take(&mut p, 1) && take(&mut p, 16) && take(&mut p, 16) && (flags & 1 == 0 || take(&mut p, 12))
        }
        2 => {
            let Some(t) = vi(&mut p) else { return false };
            t != 0 || take(&mut p, 32)
        }
        3 => {
            let Some(tflags) = vi(&mut p) else { return false };
            let unix = tflags & 0x01 != 0;
            let present = [0x02u64, 0x04, 0x08].iter().filter(|b| tflags & **b != 0).count();
            for _ in 0..present {
                if unix {
                    if !take(&mut p, 4) {
                        return false;
                    }
                } else {
                    // load_windowstime: the datetime must exist (1970 ..= 9999).
                    let Some(v) = x.get(p..p + 8) else { return false };
                    let ticks = u64::from_le_bytes(v.try_into().unwrap_or([0; 8]));
                    let secs = (ticks / 10_000_000) as i64 - 11_644_473_600;
                    if !(0..253_402_300_800).contains(&secs) {
                        return false;
                    }
                    p += 8;
                }
            }
            if unix && tflags & 0x10 != 0 {
                for _ in 0..present {
                    let Some(v) = x.get(p..p + 4) else { return false };
                    if u32::from_le_bytes(v.try_into().unwrap_or([0; 4])) > 999_999_999 {
                        return false;
                    }
                    p += 4;
                }
            }
            true
        }
        4 => vi(&mut p).is_some() && vi(&mut p).is_some(),
        5 => {
            if vi(&mut p).is_none() || vi(&mut p).is_none() {
                return false;
            }
            let Some(n) = vi(&mut p) else { return false };
            take(&mut p, n as usize)
        }
        6 => {
            let Some(flags) = vi(&mut p) else { return false };
            for bit in [0x01u64, 0x02] {
                if flags & bit != 0 {
                    let Some(n) = vi(&mut p) else { return false };
                    if !take(&mut p, n as usize) {
                        return false;
                    }
                }
            }
            for bit in [0x04u64, 0x08] {
                if flags & bit != 0 && vi(&mut p).is_none() {
                    return false;
                }
            }
            true
        }
        _ => true,
    }
}

// ── public ───────────────────────────────────────────────────────────────────

fn catalog(f: &mut Source) -> Result<Catalog, ArchiveError> {
    let head = f.at(0, 8)?;
    if head == RAR5_ID {
        parse_rar5(f)
    } else if head.starts_with(RAR3_ID) {
        parse_rar3(f)
    } else {
        unsupported("no RAR signature at the start (SFX or not RAR)")
    }
}

/// The catalog (`RarFile.infolist()` minus directories), in archive order.
pub(super) fn list_members(path: &Path) -> Result<Vec<ArchiveMember>, ArchiveError> {
    Ok(catalog(&mut Source::open(path)?)?
        .entries
        .into_iter()
        .map(|e| ArchiveMember { name: e.name, crc: e.crc, size: Some(e.size) })
        .collect())
}

/// The block that ends an archive: RAR3's, then RAR5's.
const RAR3_END: &[u8] = &[0xc4, 0x3d, 0x7b, 0x00, 0x40, 0x07, 0x00];
const RAR5_END: &[u8] = &[0x1d, 0x77, 0x56, 0x51, 0x03, 0x05, 0x04, 0x00];

/// Write the archive to `out` without the members in `gone`: the blocks of the others as they
/// are. The recovery record and the quick open data describe the old archive and are left out.
///
/// A solid archive is refused (its files are compressed as one, and only WinRAR can pack them
/// again), and so are archives that are locked or signed.
pub(super) fn write_without<W: Write>(path: &Path, old: &mut edit::Old, gone: &HashSet<String>, mut out: W) -> Result<W, ArchiveError> {
    let mut f = Source::open(path)?;
    let rar5 = f.at(0, 8)? == RAR5_ID;
    let cat = catalog(&mut f)?;
    if !cat.whole || cat.blocks.last().is_some_and(|b| b.end > f.size()) {
        return unsupported("the RAR archive cannot be read to its end (damaged or encrypted)");
    }
    if cat.entries.iter().any(|e| e.solid) {
        return unsupported("a solid RAR archive: its files are compressed as one, and only WinRAR can pack them again");
    }
    let goes = |e: &Entry| gone.contains(&e.name);
    if cat.entries.iter().any(|e| e.linked && !goes(e)) && cat.entries.iter().any(goes) {
        return unsupported("a RAR archive with files stored as links to others");
    }
    out.write_all(if rar5 { RAR5_ID } else { RAR3_ID })?;
    let mut parent_goes = false;
    for b in &cat.blocks {
        let stays = match &b.role {
            Role::Main(header) => {
                out.write_all(&if rar5 { rar5_main(header)? } else { rar3_main(header)? })?;
                false
            }
            Role::File(member) => {
                parent_goes = member.is_some_and(|k| goes(&cat.entries[k]));
                !parent_goes
            }
            Role::Service { name, child } => !matches!(name.as_str(), "RR" | "QO" | "AV") && !(*child && parent_goes),
        };
        if stays {
            edit::copy_range(old, b.start, b.end, &mut out)?;
        }
    }
    out.write_all(if rar5 { RAR5_END } else { RAR3_END })?;
    Ok(out)
}

/// A RAR3 archive header for the archive without its recovery record.
fn rar3_main(header: &[u8]) -> Result<Vec<u8>, ArchiveError> {
    let flags = u16::from_le_bytes([header[3], header[4]]);
    if flags & 0x0004 != 0 {
        return unsupported("a locked RAR archive");
    }
    if flags & 0x0020 != 0 {
        return unsupported("a signed RAR archive");
    }
    let mut h = header.to_vec();
    h[3..5].copy_from_slice(&(flags & !0x0040).to_le_bytes());
    // The checksum covers the header's own fields: 13 bytes, one more with an encryption version.
    let end = if flags & 0x0200 != 0 { 14 } else { 13 };
    let crc = crc32fast::hash(h.get(2..end).ok_or_else(|| short("archive header"))?) as u16;
    h[..2].copy_from_slice(&crc.to_le_bytes());
    Ok(h)
}

/// `v` as RAR5 writes numbers.
fn to_vint(mut v: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
    out
}

/// A RAR5 header: its checksum and size, then `body`.
fn rar5_header(body: &[u8]) -> Vec<u8> {
    let sized = [&to_vint(body.len() as u64), body].concat();
    [&crc32fast::hash(&sized).to_le_bytes()[..], &sized].concat()
}

/// A RAR5 archive header for the archive without its recovery record, and without the record
/// of where that and the quick open data begin.
fn rar5_main(header: &[u8]) -> Result<Vec<u8>, ArchiveError> {
    let (_, pos) = field(header, 4)?;
    let (_, pos) = field(header, pos)?;
    let (flags, mut pos) = field(header, pos)?;
    let mut extra_size = 0;
    if flags & 0x01 != 0 {
        (extra_size, pos) = field(header, pos)?;
    }
    if flags & 0x02 != 0 {
        return unsupported("a RAR5 archive header with data");
    }
    let (archive_flags, _) = field(header, pos)?;
    if archive_flags & 0x10 != 0 {
        return unsupported("a locked RAR archive");
    }
    let mut extra = Vec::new();
    let Some(mut at) = usize::try_from(extra_size).ok().and_then(|n| header.len().checked_sub(n)) else { return bad() };
    while at < header.len() {
        let (size, start) = field(header, at)?;
        let end = usize::try_from(size).ok().and_then(|n| start.checked_add(n));
        let Some(record) = end.and_then(|end| header.get(start..end)) else { return bad() };
        if field(record, 0)?.0 != 1 {
            extra.extend_from_slice(&header[at..start + record.len()]);
        }
        at = start + record.len();
    }
    let mut body = to_vint(1);
    body.extend(to_vint(if extra.is_empty() { flags & !0x01 } else { flags }));
    if !extra.is_empty() {
        body.extend(to_vint(extra.len() as u64));
    }
    body.extend(to_vint(archive_flags & !0x08));
    body.extend(extra);
    Ok(rar5_header(&body))
}

/// Members given to one UnRAR run: their names go on its command line.
const UNRAR_BATCH: usize = 200;

/// What an UnRAR run may print beyond the sizes of the members asked for.
const UNRAR_MARGIN: u64 = 1 << 20;

/// Whether a member's name can go on UnRAR's command line as a name: UnRAR reads
/// `*` and `?` as wildcards (one name would print every member it matches), an
/// argument starting with `@` as a list file to open (`-@` turns that off too)
/// and one starting with `-` as a switch. Such names come from the archive, and so
/// from anywhere.
fn unrar_may_name(name: &str) -> bool {
    !name.contains(['*', '?']) && !name.starts_with(['@', '-'])
}

/// How long one UnRAR run may take when it decodes `decoded` bytes (a solid
/// archive is decoded from its start, so everything before the last member asked
/// for counts): a minute, and a second for each 10 MiB.
fn unrar_time_limit(decoded: u64) -> Duration {
    Duration::from_secs(60 + decoded / (10 << 20))
}

/// The UnRAR run that prints `members`. `-cfg-`: without its configuration file, whose
/// lookup takes longer than starting it (50 ms against 15 on Windows) and whose switches
/// could change what it prints. `alone`: without threads of its own.
fn unrar_command(path: &Path, unrar: &str, members: &[&str], alone: bool) -> Command {
    let names = members.iter().map(|m| m.replace('/', std::path::MAIN_SEPARATOR_STR));
    let mut cmd = Command::new(unrar);
    cmd.args(["p", "-cfg-", "-inul", "-p-", "-@"]).args(alone.then_some("-mt1")).arg("--").arg(path).args(names);
    stl_proc::no_console(&mut cmd);
    cmd
}

/// Whether this UnRAR can be told to use one thread; one built without threads ends with an
/// error. Asked once.
fn takes_threads(unrar: &str) -> bool {
    static ANSWER: Mutex<Option<(String, bool)>> = Mutex::new(None);
    let mut answer = ANSWER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((of, takes)) = &*answer
        && of == unrar
    {
        return *takes;
    }
    let mut cmd = Command::new(unrar);
    stl_proc::no_console(cmd.args(["-cfg-", "-inul", "-mt1"]));
    let takes = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    *answer = Some((unrar.to_string(), takes));
    takes
}

/// What UnRAR prints for `members`, one after the other in archive order: at
/// most `cap` bytes, and nothing when it takes longer than `limit` (an error).
fn unrar_print(path: &Path, unrar: &str, members: &[&str], cap: u64, limit: Duration) -> Result<Vec<u8>, ArchiveError> {
    // Its threads take a third more of the processors' time than one does, which pays only
    // where they have nothing else to do.
    let alone = stl_proc::is_in_background() && takes_threads(unrar);
    run_capped(&mut unrar_command(path, unrar, members, alone), cap, limit)?.ok_or_else(|| {
        let e = std::io::Error::new(std::io::ErrorKind::TimedOut, format!("UnRAR did not finish within {} s", limit.as_secs()));
        ArchiveError::Io(e)
    })
}

/// What `cmd` prints, at most `cap` bytes: the run ends there, or after `limit`
/// (then `None`).
fn run_capped(cmd: &mut Command, cap: u64, limit: Duration) -> std::io::Result<Option<Vec<u8>>> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let stdout = child.stdout.take().expect("stdout is piped");
    let (done, finished) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let read = stdout.take(cap).read_to_end(&mut out);
        let _ = done.send(());
        read.map(|_| out)
    });
    let in_time = finished.recv_timeout(limit).is_ok();
    // At the cap it may still be printing, and past the limit it may never stop.
    let _ = child.kill();
    let _ = child.wait();
    let out = reader.join().map_err(|_| std::io::Error::other("reading UnRAR's output failed"))??;
    Ok(in_time.then_some(out))
}

/// Whether `data` is the member `e`.
fn good(e: &Entry, data: &[u8]) -> bool {
    data.len() as u64 == e.size && crc32fast::hash(data) == e.crc
}

/// Those of `members`, which are not compressed, that are in good order.
fn read_stored<'a>(f: &mut Source, mut members: Vec<(&'a str, &Entry)>) -> Result<Vec<(&'a str, Vec<u8>)>, ArchiveError> {
    let len = |e: &Entry| e.compress_size.min(e.size);
    members.sort_by_key(|(_, e)| e.data_offset);
    f.expect(members.iter().map(|(_, e)| (e.data_offset, e.data_offset.saturating_add(len(e)))).collect());
    let mut read = Vec::new();
    for (name, e) in members {
        let data = f.own(e.data_offset, len(e))?;
        if good(e, &data) {
            read.push((name, data));
        }
    }
    Ok(read)
}

/// `RarFile.read(name)` for each name, as `_RarReader.read_batch` collects it:
/// missing names, empty data and members `rarfile` fails to read are left out. So
/// are members this reader cannot read (encrypted, or compressed without UnRAR),
/// unless nothing else was read: then the call fails, as for ZIP.
///
/// One UnRAR run reads the compressed members: a solid archive is decoded from its
/// start for each run. Its output is cut by the sizes in the catalog, and a piece
/// with the wrong CRC (a member UnRAR failed on shifts the rest) is read on its own.
pub(super) fn read_members(
    path: &Path,
    names: &[String],
    unrar: &str,
    mut budget: super::ReadBudget,
) -> Result<Vec<(String, Vec<u8>)>, ArchiveError> {
    let mut f = Source::open(path)?;
    let cat = catalog(&mut f)?;
    let mut read: std::collections::HashMap<&str, Vec<u8>> = std::collections::HashMap::new();
    let mut skipped = None;
    let mut stored: Vec<(&str, &Entry)> = Vec::new();
    let mut queue: Vec<(usize, &str, &Entry)> = Vec::new();
    for name in names {
        // getinfo: the last entry with that name.
        let Some((at, e)) = cat.entries.iter().enumerate().rev().find(|(_, e)| e.name == name.trim_end_matches('/')) else { continue };
        if e.password || !e.has_crc {
            skipped = Some("encrypted member or member without a CRC32");
        } else if !budget.take(e.size) {
            skipped = Some(super::OVER_READ_LIMIT);
        } else if e.stored {
            stored.push((name, e));
        } else if unrar.is_empty() || !Path::new(unrar).is_file() {
            skipped = Some("no UnRAR tool configured");
        } else if !unrar_may_name(name) {
            skipped = Some("member name UnRAR would read as a pattern, a list file or a switch");
        } else {
            queue.push((at, name, e));
        }
    }
    read.extend(read_stored(&mut f, stored)?);
    drop(f);
    queue.sort_by_key(|(at, ..)| *at);
    queue.dedup_by_key(|(at, ..)| *at);
    // What a run decodes to reach the member at `at`: everything before it too.
    let decoded = |at: usize| cat.entries[..=at].iter().map(|e| e.size).sum::<u64>();
    for batch in queue.chunks(UNRAR_BATCH) {
        let members: Vec<&str> = batch.iter().map(|(_, name, _)| *name).collect();
        let cap = batch.iter().map(|(_, _, e)| e.size).sum::<u64>() + UNRAR_MARGIN;
        let last = batch.last().map_or(0, |(at, ..)| *at);
        let output = unrar_print(path, unrar, &members, cap, unrar_time_limit(decoded(last)))?;
        let mut rest = output.as_slice();
        for (at, name, e) in batch {
            let (piece, after) = rest.split_at((e.size as usize).min(rest.len()));
            rest = after;
            if good(e, piece) {
                read.insert(name, piece.to_vec());
            } else {
                // rarfile raises on a short read or bad CRC; read_batch skips it.
                let alone = unrar_print(path, unrar, &[name], e.size + UNRAR_MARGIN, unrar_time_limit(decoded(*at)))?;
                if good(e, &alone) {
                    read.insert(name, alone);
                }
            }
        }
    }
    let mut out = Vec::new();
    for name in names {
        if let Some(data) = read.get(name.as_str()).filter(|d| !d.is_empty()) {
            out.push((name.clone(), data.clone()));
        }
    }
    match skipped {
        Some(why) if out.is_empty() => unsupported(why),
        _ => Ok(out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoders_match_python() {
        assert_eq!(decode_name("héllo".as_bytes()), "héllo");
        assert_eq!(decode_name(b"a\x00b\x00"), "a\u{0}b\u{0}"); // valid UTF-8 first
        assert_eq!(decode_name(b"\xe9t\xe9"), "été");
        assert_eq!(decode_name(b"\xe9\x00"), "é"); // UTF-16LE before cp1252
        assert_eq!(cp1252_replace(b"\x80\x81\xe9"), "\u{20ac}\u{fffd}é");
        assert_eq!(utf16le_replace(b"a\x00\x00\xd8"), "a\u{fffd}");
        assert_eq!(vint(&[0x81, 0x01], 0), Some((129, 2)));
    }

    /// A RAR5 archive of files that are not compressed.
    fn write_rar5(path: &Path, members: &[(&str, Vec<u8>)]) {
        let vint = |mut v: u64| {
            let mut out = Vec::new();
            while v >= 0x80 {
                out.push(v as u8 | 0x80);
                v >>= 7;
            }
            out.push(v as u8);
            out
        };
        let block = |body: Vec<u8>| {
            let sized = [vint(body.len() as u64), body].concat();
            [crc32fast::hash(&sized).to_le_bytes().to_vec(), sized].concat()
        };
        let mut out = [RAR5_ID.to_vec(), block(vec![1, 0, 0])].concat();
        for (name, data) in members {
            let (size, crc) = (vint(data.len() as u64), crc32fast::hash(data).to_le_bytes().to_vec());
            // A file with a data area and a CRC, stored, from Windows.
            out.extend(block([vec![2, 2], size.clone(), vec![4], size, vec![0x20], crc, vec![0, 0], vint(name.len() as u64), name.as_bytes().to_vec()].concat()));
            out.extend(data);
        }
        out.extend(block(vec![5, 0, 0]));
        std::fs::write(path, out).unwrap();
    }

    /// A RAR3 block: its checksum, then `typ`, `flags`, its size and `body`.
    fn rar3_block(typ: u8, flags: u16, body: &[u8]) -> Vec<u8> {
        let mut b = vec![typ];
        b.extend(flags.to_le_bytes());
        b.extend((7 + body.len() as u16).to_le_bytes());
        b.extend(body);
        [((crc32fast::hash(&b) & 0xffff) as u16).to_le_bytes().to_vec(), b].concat()
    }

    /// A stored RAR3 file block (`0x74`) or sub-block (`0x7a`) and its data; `tail` follows the name.
    fn rar3_member(typ: u8, flags: u16, name: &[u8], data: &[u8], tail: &[u8]) -> Vec<u8> {
        let size = (data.len() as u32).to_le_bytes();
        let mut b = [size, size].concat();
        b.push(2); // Windows
        b.extend(crc32fast::hash(data).to_le_bytes());
        b.extend([0; 4]); // the time
        b.extend([29, 0x30]); // version, stored
        b.extend((name.len() as u16).to_le_bytes());
        b.extend([0; 4]); // attributes
        if flags & 0x0100 != 0 {
            b.extend([0; 8]); // the high halves of the sizes
        }
        b.extend(name);
        b.extend(tail);
        [rar3_block(typ, flags | 0x8000, &b), data.to_vec()].concat()
    }

    fn rar3_archive(blocks: &[Vec<u8>]) -> Vec<u8> {
        [RAR3_ID.to_vec(), rar3_block(0x73, 0, &[0; 6]), blocks.concat(), rar3_block(0x7b, 0, &[])].concat()
    }

    #[test]
    fn rar3_blocks_give_the_members() {
        let read = |blocks: &[Vec<u8>]| parse_rar3(&mut std::io::Cursor::new(rar3_archive(blocks)));
        let c = read(&[
            rar3_member(0x74, 0, b"parts\\body.stl", b"solid", &[]),
            rar3_member(0x74, 0x00E0, b"parts", b"", &[]),
            rar3_member(0x74, 0x0800, b"old.stl", b"older version", &[]),
            rar3_member(0x74, 0x0100, b"large.stl", b"12", &[]),
            rar3_member(0x74, 0x0200, b"plain.stl", b"3", &[]),
            rar3_member(0x74, 0x0404, b"secret.stl", b"4", &[0; 8]),
            rar3_member(0x74, 0x1000, b"timed.stl", b"5", &[0, 0]),
            rar3_member(0x7a, 0, b"RR", b"recovery", &[]),
            rar3_member(0x74, 0, b"last.stl", b"end", &[]),
        ])
        .unwrap();
        let got: Vec<_> = c.entries.iter().map(|e| (e.name.as_str(), e.size, e.stored, e.password)).collect();
        assert_eq!(
            got,
            [
                ("parts/body.stl", 5, true, false),
                ("large.stl", 2, true, false),
                ("plain.stl", 1, true, false),
                ("secret.stl", 1, true, true),
                ("timed.stl", 1, true, false),
                ("last.stl", 3, true, false),
            ]
        );
        assert_eq!(c.entries[5].crc, crc32fast::hash(b"end"));
        assert!(read(&[rar3_member(0x7a, 0, b"CMT", b"x", &[])]).is_err(), "a comment");
        assert!(read(&[rar3_member(0x74, 0x0001, b"a.stl", b"x", &[])]).is_err(), "goes on from another volume");
        // A damaged header ends the list, as in rarfile.
        let mut damaged = rar3_member(0x74, 0, b"b.stl", b"x", &[]);
        damaged[0] ^= 1;
        assert_eq!(read(&[rar3_member(0x74, 0, b"a.stl", b"x", &[]), damaged]).unwrap().entries.len(), 1);
    }

    /// What is left of the archive at `path` without `names`, read back.
    fn without(path: &Path, names: &[&str]) -> Result<Vec<u8>, String> {
        let (dest, names) = (path.with_extension("new"), names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
        edit::remove_members(path, &names, &dest, &crate::control::Control::new())?;
        Ok(std::fs::read(dest).unwrap())
    }

    #[test]
    fn rar3_files_are_removed_with_their_sub_blocks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.rar");
        let (a, b) = (rar3_member(0x74, 0, b"a.stl", b"aaa", &[]), rar3_member(0x74, 0, b"b.stl", b"bbb", &[]));
        let (stream, recovery) = (rar3_member(0x7a, 0, b"STM", b"stream", &[]), rar3_member(0x7a, 0, b"RR", b"recovery", &[]));
        let archive = |flags: u16, blocks: &[&[u8]], end: &[u8]| [RAR3_ID, &rar3_block(0x73, flags, &[0; 6]), &blocks.concat(), end].concat();
        let end = rar3_block(0x7b, 0x4000, &[]);
        assert_eq!(end, RAR3_END);
        std::fs::write(&path, archive(0x0040, &[&a, &stream, &b, &stream, &recovery], &end)).unwrap();
        assert!(without(&path, &["a.stl"]).unwrap() == archive(0, &[&b, &stream], &end));

        // What would be damaged by it is refused: a solid, a locked, a truncated archive.
        std::fs::write(&path, archive(0x0008, &[&a, &rar3_member(0x74, 0x0010, b"b.stl", b"bbb", &[])], &end)).unwrap();
        assert!(without(&path, &["a.stl"]).unwrap_err().contains("solid"));
        std::fs::write(&path, archive(0x0004, &[&a, &b], &end)).unwrap();
        assert!(without(&path, &["a.stl"]).unwrap_err().contains("locked"));
        std::fs::write(&path, archive(0, &[&a, &b, &a[..20]], &[])).unwrap();
        assert!(without(&path, &["a.stl"]).unwrap_err().contains("to its end"));
    }

    #[test]
    fn rar5_files_are_removed_and_the_header_forgets_the_recovery_record() {
        let dir = tempfile::tempdir().unwrap();
        let (path, want) = (dir.path().join("a.rar"), dir.path().join("b.rar"));
        let (a, b) = (("a.stl", b"aaa".to_vec()), ("b.stl", b"bbb".to_vec()));
        write_rar5(&path, &[a, b.clone()]);
        write_rar5(&want, &[b]);
        let end = |bytes: Vec<u8>| [&bytes[..bytes.len() - 8], RAR5_END].concat();
        assert!(without(&path, &["a.stl"]).unwrap() == end(std::fs::read(&want).unwrap()));
        assert_eq!(rar5_header(&[5, 4, 0]), RAR5_END);
        // The place of the recovery record (type 1) goes, the archive's name (type 2) stays.
        let (locator, name) = ([3, 1, 1, 9], [3, 2, 0, 7]);
        let header = rar5_header(&[&[1, 1, 8, 8][..], &locator, &name].concat());
        assert_eq!(rar5_main(&header).unwrap(), rar5_header(&[&[1, 1, 4, 0][..], &name].concat()));
        assert_eq!(rar5_main(&rar5_header(&[&[1, 1, 4, 8][..], &locator].concat())).unwrap(), rar5_header(&[1, 0, 0]));
        assert!(rar5_main(&rar5_header(&[1, 0, 0x10])).is_err(), "locked");
    }

    #[test]
    fn stored_members_are_read_in_few_requests() {
        use crate::reads::tests::{noise, requests};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.rar");
        let sizes = [("a.jpg", 300_000), ("b.jpg", 200_000), ("model.stl", 9 << 20), ("c.jpg", 100_000), ("rest.stl", 500_000)];
        let mut members: Vec<(&str, Vec<u8>)> = sizes.iter().zip(1..).map(|((name, size), seed)| (*name, noise(seed, *size))).collect();
        write_rar5(&path, &members);
        let of = |members: &[(&str, Vec<u8>)], names: &[&str]| -> Vec<(String, Vec<u8>)> {
            names.iter().map(|n| (n.to_string(), members.iter().find(|(name, _)| name == n).unwrap().1.clone())).collect()
        };
        let mut f = Source::open(&path).unwrap();
        let cat = catalog(&mut f).unwrap();
        assert_eq!(cat.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), sizes.map(|(n, _)| n));
        let before = requests(&f);
        assert!(before <= 1 + sizes.len(), "one for each header at most: {before}");
        let wanted = cat.entries.iter().filter(|e| e.name != "rest.stl").map(|e| (e.name.as_str(), e)).collect();
        assert_eq!(read_stored(&mut f, wanted).unwrap().len(), 4);
        assert_eq!(requests(&f) - before, 3, "two pictures together, the large model, the last picture");

        let read = |names: &[&str]| read_members(&path, &names.iter().map(|n| n.to_string()).collect::<Vec<_>>(), "", super::super::ReadBudget(u64::MAX));
        let names = ["c.jpg", "a.jpg", "model.stl", "b.jpg"];
        assert!(read(&names).unwrap() == of(&members, &names), "in the order asked for");
        // A damaged one costs nothing but itself.
        let mut data = std::fs::read(&path).unwrap();
        data[100_000] ^= 1;
        std::fs::write(&path, data).unwrap();
        members.remove(0);
        assert!(read(&names).unwrap() == of(&members, &["c.jpg", "model.stl", "b.jpg"]));
    }

    #[test]
    fn names_unrar_would_read_otherwise_stay_off_its_command_line() {
        for ok in ["model.stl", "images/front.png", "a-b/c@d.png", "x - y.jpg", "été/ü.png"] {
            assert!(unrar_may_name(ok), "{ok}");
        }
        for bad in ["*.png", "img?.png", "dir/*", "@list.txt", "@\\\\host\\share\\x.png", "-ep", "-@"] {
            assert!(!unrar_may_name(bad), "{bad}");
        }
    }

    #[test]
    fn unrar_gets_its_switches_before_the_names() {
        let args = |alone| -> Vec<String> {
            let cmd = unrar_command(Path::new("a.rar"), "unrar", &["dir/front.png", "b.png"], alone);
            cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
        };
        let front = ["dir", "front.png"].join(std::path::MAIN_SEPARATOR_STR);
        assert_eq!(args(false), ["p", "-cfg-", "-inul", "-p-", "-@", "--", "a.rar", &front, "b.png"]);
        assert_eq!(args(true), ["p", "-cfg-", "-inul", "-p-", "-@", "-mt1", "--", "a.rar", &front, "b.png"]);
        assert!(!takes_threads("no such program"));
    }

    #[test]
    fn unrar_runs_get_time_for_what_they_decode() {
        assert_eq!(unrar_time_limit(0), Duration::from_secs(60));
        assert_eq!(unrar_time_limit(10 << 30), Duration::from_secs(60 + 1024), "10 GiB");
    }

    /// A stand-in for UnRAR: a shell command (one process, so stopping it ends its output).
    fn shell(script: &str) -> Command {
        if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/d", "/c", script]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", script]);
            c
        }
    }

    #[test]
    fn a_run_that_floods_its_output_is_stopped_at_the_cap() {
        let flood = if cfg!(windows) { "for /l %i in (0,0,1) do @echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx" } else { "yes xxxxxxxxxxxxxxxxxxxxxxxx" };
        let started = std::time::Instant::now();
        let out = run_capped(&mut shell(flood), 100_000, Duration::from_secs(60)).unwrap().expect("in time");
        assert_eq!(out.len(), 100_000);
        assert!(started.elapsed() < Duration::from_secs(30), "{:?}", started.elapsed());
    }

    #[test]
    fn a_run_that_hangs_is_stopped_after_its_time() {
        let hang = if cfg!(windows) { "for /l %i in (0,0,1) do @rem" } else { "sleep 60" };
        let started = std::time::Instant::now();
        assert_eq!(run_capped(&mut shell(hang), 1000, Duration::from_millis(500)).unwrap(), None);
        assert!(started.elapsed() < Duration::from_secs(30), "{:?}", started.elapsed());
    }

    #[test]
    fn a_run_that_ends_gives_all_it_printed() {
        let out = run_capped(&mut shell("echo hello"), 1000, Duration::from_secs(60)).unwrap().expect("in time");
        assert!(out.starts_with(b"hello"), "{out:?}");
    }
}
