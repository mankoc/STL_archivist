//! 7z catalog reader on `sevenz-rust2`, matching `py7zr`'s `SevenZipFile.list()`.
//!
//! `py7zr` lists every entry (directories and empty files included), decodes
//! names as strict UTF-16LE and then replaces `\` with `/`
//! (`archiveinfo.py`); entries without a stored CRC report 0.

use std::collections::{HashSet, VecDeque};
use std::io::{Cursor, Read, Seek, Write};
use std::path::Path;
use std::sync::Arc;

use sevenz_rust2::encoder_options::Lzma2Options;
use sevenz_rust2::{Archive, ArchiveWriter, BlockDecoder, EncoderConfiguration, Password, PreparedBlock, prepare_block};

use super::{ArchiveError, ArchiveMember, edit};
use crate::ahead::{self, Pending, Queue};
use crate::control::Control;
use crate::reads::{self, Source};

/// The signature header, which an archive begins with.
const HEAD: u64 = 32;

/// Whether an archive that begins with `head` has no entries: a valid signature header
/// announcing an empty next header, which is what 7-Zip writes for an archive
/// of nothing (32 bytes). py7zr lists no entries; `sevenz-rust2` fails on it.
fn is_empty_archive(head: &[u8]) -> bool {
    head.len() as u64 == HEAD
        && head[..6] == [0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c]
        && crc32fast::hash(&head[12..32]).to_le_bytes() == head[8..12]
        && head[20..32].iter().all(|&b| b == 0) // next header size and CRC
}

/// The catalog; none for an archive of nothing.
fn catalog(f: &mut Source) -> Result<Option<Archive>, ArchiveError> {
    if is_empty_archive(f.at(0, HEAD)?) {
        return Ok(None);
    }
    Archive::read(f, &Password::empty()).map(Some).map_err(map_err)
}

/// Where the first `len` bytes of a block's packed data lie. `None` for a block of several
/// streams, which are read in turns.
fn packed(archive: &Archive, block: usize, len: u64) -> Option<(u64, u64)> {
    let (firsts, sizes) = (archive.stream_map.block_first_pack_stream_index(), archive.pack_sizes());
    let first = *firsts.get(block)?;
    let after = firsts.get(block + 1).copied().unwrap_or(sizes.len());
    let offset = *archive.stream_map.pack_stream_offsets().get(first)?;
    let start = HEAD.saturating_add(archive.pack_pos()).saturating_add(offset);
    (after == first + 1).then_some((start, start.saturating_add(len.min(*sizes.get(first)?))))
}

/// The files and folders in the archive's catalog, in its order.
pub(super) fn list_members(path: &Path) -> Result<Vec<ArchiveMember>, ArchiveError> {
    let Some(archive) = catalog(&mut Source::open(path)?)? else { return Ok(Vec::new()) };
    Ok(archive
        .files
        .iter()
        .map(|f| ArchiveMember {
            name: f.name.replace('\\', "/"),
            crc: if f.has_crc { f.crc as u32 } else { 0 },
            size: Some(f.size),
        })
        .collect())
}

/// Decompress the named members, decoding only the blocks that hold them.
///
/// Inside a solid block everything before a wanted file must be decoded too;
/// unwanted entries are drained and decoding of a block stops after its last
/// wanted file. Any decode or CRC error fails the whole call.
pub(super) fn read_members(
    path: &Path,
    wanted: &[String],
    budget: super::ReadBudget,
) -> Result<Vec<(String, Vec<u8>)>, ArchiveError> {
    read_from(&mut Source::open(path)?, wanted, budget)
}

fn read_from(f: &mut Source, wanted: &[String], mut budget: super::ReadBudget) -> Result<Vec<(String, Vec<u8>)>, ArchiveError> {
    use std::collections::HashMap;

    let Some(archive) = catalog(f)? else { return Ok(Vec::new()) };
    let asked: HashSet<&str> = wanted.iter().map(String::as_str).collect();

    // Wanted files per block and the last of them, in archive order while they fit the
    // budget; files without a stream are empty and skipped.
    let mut wanted: HashSet<String> = HashSet::new();
    let mut over = false;
    let mut per_block: HashMap<usize, (usize, usize)> = HashMap::new();
    for (k, f) in archive.files.iter().enumerate() {
        let name = f.name.replace('\\', "/");
        if let Some(b) = archive.stream_map.file_block_index[k]
            && f.size > 0
            && asked.contains(name.as_str())
        {
            if budget.take(f.size) {
                wanted.insert(name);
                let (files, last) = per_block.entry(b).or_default();
                (*files, *last) = (*files + 1, k);
            } else {
                over = true;
            }
        }
    }
    let mut blocks: Vec<(usize, (usize, usize))> = per_block.into_iter().collect();
    blocks.sort_unstable();

    let mut failed = over.then(|| ArchiveError::Unsupported(super::OVER_READ_LIMIT.into()));
    let streams = streams(&archive);
    blocks.retain(|&(block, _)| {
        let readable = decodable(&archive, block, streams[block]);
        if !readable {
            failed = Some(ArchiveError::Unsupported("7z block interleaves empty entries".into()));
        }
        readable
    });

    // What the blocks' packed data takes up to the last file wanted, which is about what the
    // files hold at most; in pieces, for it is decoded as it is read.
    let mut places = Vec::new();
    for &(block, (_, last)) in &blocks {
        let files = archive.files.get(archive.stream_map.block_first_file_index[block]..=last).unwrap_or_default();
        let size = files.iter().fold(0, |sum: u64, f| sum.saturating_add(f.size));
        let (mut from, until) = packed(&archive, block, size.saturating_add(size / 50)).unwrap_or_default();
        while from < until.min(f.size()) {
            let next = until.min(from + reads::MOST);
            places.push((from, next));
            from = next;
        }
    }
    f.expect(places);

    let mut out: HashMap<String, Vec<u8>> = HashMap::new();
    let password = Password::empty();
    for (block, (mut remaining, _)) in blocks {
        let decoded = BlockDecoder::new(1, block, &archive, &password, f)
            .for_each_entries(&mut |entry, reader| {
                let name = entry.name.replace('\\', "/");
                if entry.size > 0 && wanted.contains(name.as_str()) {
                    let mut data = Vec::with_capacity(entry.size.min(1 << 26) as usize);
                    reader.read_to_end(&mut data)?;
                    out.insert(name, data);
                    remaining -= 1;
                    Ok(remaining > 0)
                } else {
                    std::io::copy(reader, &mut std::io::sink())?;
                    Ok(true)
                }
            })
            .map_err(map_err);
        // A block that can't be decoded (encrypted, damaged) costs its own members.
        if let Err(e) = decoded {
            failed = Some(e);
        }
    }
    if let Some(e) = failed.filter(|_| out.is_empty()) {
        return Err(e);
    }
    let mut out: Vec<(String, Vec<u8>)> = out.into_iter().filter(|(_, d)| !d.is_empty()).collect();
    out.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// How many files with data each block has.
fn streams(archive: &Archive) -> Vec<usize> {
    let mut streams = vec![0usize; archive.blocks.len()];
    for (f, b) in archive.files.iter().zip(&archive.stream_map.file_block_index) {
        if let Some(b) = *b
            && f.has_stream
        {
            streams[b] += 1;
        }
    }
    streams
}

/// Whether `BlockDecoder` gives all of a block's `streams` files. It visits files `first ..
/// first + num_unpack_sub_streams`, so an entry without a stream (directory, empty file) inside
/// a solid block hides the block's last files (py7zr writes such archives). Those are refused.
fn decodable(archive: &Archive, block: usize, streams: usize) -> bool {
    let first = archive.stream_map.block_first_file_index[block];
    archive.files[first..first + streams].iter().all(|f| f.has_stream)
}

/// What each thread packs on its own of a larger file: more packs better and takes more memory.
const CHUNK: u64 = 16 << 20;
/// The most threads that pack: each takes up to 200 MB with what it works on.
const MOST_THREADS: usize = 16;
/// The most bytes of unpacked files held while `threads` threads pack them. A larger file goes
/// from the old archive to the new one as it is read. It also bounds the pieces packed at once.
fn most_held(threads: usize) -> u64 {
    2 * CHUNK * threads as u64
}

/// How a file of `size` bytes is packed, by at most `threads` threads.
fn method(size: u64, threads: usize) -> EncoderConfiguration {
    Lzma2Options::from_level_mt(6, size.div_ceil(CHUNK).clamp(1, threads as u64) as u32, CHUNK).into()
}

/// A file to pack; reading it fails once a stop is requested.
struct Unpacked<'a>(Cursor<Vec<u8>>, &'a Control);

impl Read for Unpacked<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.1.is_stopped() { Err(std::io::Error::other("stopped")) } else { self.0.read(buf) }
    }
}

/// Files being packed by the threads of a queue, each a block of its own, to be written in the
/// order they came.
#[derive(Default)]
struct Packing {
    /// The sizes of the files, and what they are packed to.
    coming: VecDeque<(u64, Pending<Result<PreparedBlock, sevenz_rust2::Error>>)>,
    held: u64,
}

impl Packing {
    /// Write the first files until at most `most` bytes are held.
    fn write_down_to<W: Write + Seek>(&mut self, most: u64, w: &mut ArchiveWriter<W>) -> Result<(), sevenz_rust2::Error> {
        while self.held > most || most == 0 {
            let Some((size, block)) = self.coming.pop_front() else { break };
            w.push_prepared_block(block.wait()?)?;
            self.held -= size;
        }
        Ok(())
    }
}

/// Write the archive to `out` without the members in `gone`. A block that keeps all its files
/// is copied as it is packed; what stays of any other is packed again (LZMA2), several files at
/// a time.
pub(super) fn write_without<W: Write + Seek>(old: &mut edit::Old, gone: &HashSet<String>, out: W, ctl: &Control) -> Result<W, ArchiveError> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(MOST_THREADS));
    let pool = ahead::workers(threads)?;
    ahead::with_queue(&pool, |queue| write_kept(old, gone, out, ctl, queue, threads))
}

fn write_kept<'env, W: Write + Seek>(
    old: &mut edit::Old,
    gone: &HashSet<String>,
    out: W,
    ctl: &'env Control,
    queue: &Queue<'env>,
    threads: usize,
) -> Result<W, ArchiveError> {
    let password = Password::empty();
    let archive = Archive::read(old, &password).map_err(map_err)?;
    let goes = |name: &str| gone.contains(&name.replace('\\', "/"));
    let mut w = ArchiveWriter::new(out).map_err(map_err)?;
    let mut packing = Packing::default();
    let most = most_held(threads);
    let streams = streams(&archive);
    for (block, &streams) in streams.iter().enumerate() {
        let files = archive.files.iter().zip(&archive.stream_map.file_block_index).filter(|(f, b)| f.has_stream && **b == Some(block));
        let going = files.filter(|(f, _)| goes(&f.name)).count();
        if going == 0 {
            packing.write_down_to(0, &mut w).map_err(map_err)?;
            w.push_raw_block(&archive, block, old, |e| e.name.clone()).map_err(map_err)?;
        } else if going < streams {
            if !decodable(&archive, block, streams) {
                return Err(ArchiveError::Unsupported("7z block interleaves empty entries".into()));
            }
            BlockDecoder::new(1, block, &archive, &password, old)
                .for_each_entries(&mut |entry, reader| {
                    if goes(&entry.name) {
                        std::io::copy(reader, &mut std::io::sink())?;
                    } else if entry.size > most {
                        packing.write_down_to(0, &mut w)?;
                        w.set_content_methods(vec![method(entry.size, threads)]);
                        w.push_archive_entry(entry.clone(), Some(reader))?;
                    } else {
                        packing.write_down_to(most - entry.size, &mut w)?;
                        let mut data = Vec::new();
                        reader.read_to_end(&mut data)?;
                        let (entry, size) = (entry.clone(), entry.size);
                        let block = queue.last(move |_| {
                            let methods = Arc::new(vec![method(size, threads)]);
                            prepare_block(methods, vec![entry], vec![Unpacked(Cursor::new(data), ctl).into()])
                        });
                        packing.coming.push_back((size, block));
                        packing.held += size;
                    }
                    Ok(true)
                })
                .map_err(map_err)?;
        }
    }
    packing.write_down_to(0, &mut w).map_err(map_err)?;
    for f in archive.files.iter().filter(|f| !f.has_stream && !goes(&f.name)) {
        w.push_archive_entry(f.clone(), None::<&[u8]>).map_err(map_err)?;
    }
    Ok(w.finish()?)
}

fn map_err(e: sevenz_rust2::Error) -> ArchiveError {
    match e {
        sevenz_rust2::Error::Io(io, _) => ArchiveError::Io(io),
        other => ArchiveError::Format(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> super::super::ReadBudget {
        super::super::ReadBudget(u64::MAX)
    }

    #[test]
    fn blocks_are_read_in_few_requests_and_no_further_than_needed() {
        use crate::reads::tests::{bytes, noise, requests, MB};
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("m.7z");
        let (copy, lzma) = (sevenz_rust2::EncoderMethod::COPY, sevenz_rust2::EncoderMethod::LZMA2);
        for (solid, method, model) in [(false, copy, 12 * MB), (true, copy, 12 * MB), (true, lzma, MB)] {
            let files = [("a.jpg", 200_000), ("b.jpg", 100_000), ("model.stl", model), ("c.jpg", 100_000), ("rest.stl", MB)];
            let files: Vec<(&str, Vec<u8>)> = files.iter().zip(1..).map(|((name, size), seed)| (*name, noise(seed, *size as usize))).collect();
            let mut w = sevenz_rust2::ArchiveWriter::create(&p).unwrap();
            w.set_content_methods(vec![method.into()]);
            let entries: Vec<_> = files.iter().map(|(name, _)| sevenz_rust2::ArchiveEntry::new_file(name)).collect();
            if solid {
                w.push_archive_entries(entries, files.iter().map(|(_, d)| std::io::Cursor::new(d.clone()).into()).collect()).unwrap();
            } else {
                for (entry, (_, d)) in entries.into_iter().zip(&files) {
                    w.push_archive_entry(entry, Some(std::io::Cursor::new(d.clone()))).unwrap();
                }
            }
            w.finish().unwrap();
            let read = |names: &[&str]| {
                let mut f = Source::open(&p).unwrap();
                let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
                let read = read_from(&mut f, &names, all()).unwrap();
                assert!(read.iter().all(|(n, d)| files.iter().any(|(name, data)| n == name && d == data)));
                assert_eq!(read.len(), names.len());
                (requests(&f) - 2, bytes(&f)) // without those for the catalog
            };
            let (n, size) = read(&["a.jpg", "b.jpg"]);
            assert!(n == 1 && size < MB / 2, "{solid} {method:?}: {n} requests, {size} bytes");
            let (n, size) = read(&["a.jpg", "c.jpg"]);
            let most = if solid { model + MB } else { MB / 2 };
            assert!(n == model.div_ceil(reads::MOST) as usize && size < most, "{solid} {method:?}: {n} requests, {size} bytes");
        }
    }

    /// What 7-Zip writes for an archive of nothing: the signature header alone.
    fn empty_7z() -> Vec<u8> {
        let mut b = vec![0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c, 0x00, 0x04, 0x8d, 0x9b, 0xd5, 0x0f];
        b.resize(32, 0);
        b
    }

    #[test]
    fn a_block_that_cannot_be_read_costs_only_its_members() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("two.7z");
        let mut w = sevenz_rust2::ArchiveWriter::create(&p).unwrap();
        w.set_content_methods(vec![sevenz_rust2::EncoderMethod::COPY.into()]);
        for (name, data) in [("a.jpg", b"aaaaaaaa"), ("b.jpg", b"bbbbbbbb")] {
            w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(std::io::Cursor::new(&data[..]))).unwrap();
        }
        w.finish().unwrap();
        let mut bytes = std::fs::read(&p).unwrap();
        bytes[32] ^= 1; // the first block's data, after the signature header
        std::fs::write(&p, &bytes).unwrap();
        let names = ["a.jpg".to_string(), "b.jpg".to_string()];
        assert_eq!(read_members(&p, &names, all()).unwrap(), [("b.jpg".to_string(), b"bbbbbbbb".to_vec())]);
        assert!(read_members(&p, &names[..1], all()).is_err(), "with nothing else to give, it says why");
    }

    #[test]
    fn an_empty_archive_lists_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("empty.7z");
        std::fs::write(&p, empty_7z()).unwrap();
        assert_eq!(list_members(&p).unwrap(), Vec::<ArchiveMember>::new(), "as py7zr 1.1.4 lists it");
        assert_eq!(read_members(&p, &["x.stl".into()], all()).unwrap(), Vec::<(String, Vec<u8>)>::new());
        assert_eq!(crate::archive::fingerprint(&p).unwrap(), crate::archive::fingerprint_of(&[]));

        // A wrong start header CRC, or a header that announces more, is still refused.
        let mut bad = empty_7z();
        bad[8] ^= 1;
        std::fs::write(&p, bad).unwrap();
        assert!(list_members(&p).is_err());
        let mut more = empty_7z();
        more[20] = 1;
        let crc = crc32fast::hash(&more[12..32]).to_le_bytes();
        more[8..12].copy_from_slice(&crc);
        std::fs::write(&p, more).unwrap();
        assert!(list_members(&p).is_err(), "a next header that is not there");
    }
}
