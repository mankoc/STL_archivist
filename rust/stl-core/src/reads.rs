//! Reading files in few, large requests.
//!
//! A hard disk has to go to where a request begins, which takes it as long as reading another
//! megabyte or two, and goes elsewhere between two requests when several threads read. On a
//! network drive each request is a round trip. An SSD minds neither.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// The least read at a time.
const LEAST: u64 = 16 << 10;
/// The end of a file is read whole: there lies the catalog of a ZIP or 7z archive.
const END: u64 = 128 << 10;
/// What is expected is read along when no more than this lies before it, and this much in all.
const GAP: u64 = 256 << 10;
/// The most bytes one request takes.
pub(crate) const MOST: u64 = 8 << 20;

/// A file, with the part of it that was read last in memory.
pub(crate) struct Source {
    file: File,
    len: u64,
    /// The part, and where in the file it begins.
    part: Vec<u8>,
    start: u64,
    /// See [`Source::expect`].
    expected: Vec<(u64, u64)>,
    /// Where the next [`Read`] begins.
    pos: u64,
    #[cfg(test)]
    seen: Seen,
}

/// For tests: the requests made, as places in the file, and where reading fails.
#[cfg(test)]
#[derive(Default)]
struct Seen {
    requests: Vec<(u64, u64)>,
    bad: Option<u64>,
}

impl Source {
    pub(crate) fn open(path: &Path) -> io::Result<Source> {
        let mut file = File::open(path)?;
        let len = file.seek(SeekFrom::End(0))?;
        Ok(Source {
            file,
            len,
            part: Vec::new(),
            start: 0,
            expected: Vec::new(),
            pos: 0,
            #[cfg(test)]
            seen: Seen::default(),
        })
    }

    pub(crate) fn size(&self) -> u64 {
        self.len
    }

    /// What will be read next, as `(start, end)`: those that lie close together are then read in
    /// one request. Those larger than [`MOST`] are not read before they are asked for.
    pub(crate) fn expect(&mut self, mut places: Vec<(u64, u64)>) {
        places.sort_unstable();
        self.expected = places;
    }

    /// The `len` bytes from `pos` on, or as many as the file has there.
    pub(crate) fn at(&mut self, pos: u64, len: u64) -> io::Result<&[u8]> {
        let end = pos.saturating_add(len).min(self.len);
        if pos >= end {
            return Ok(&[]);
        }
        if !self.holds(pos, end) {
            self.read_part(pos, end)?;
        }
        let part = self.part.get((pos - self.start) as usize..).unwrap_or_default();
        Ok(&part[..part.len().min((end - pos) as usize)])
    }

    /// The same, for the caller to keep: what is larger than [`MOST`] is not in memory twice.
    pub(crate) fn own(&mut self, pos: u64, len: u64) -> io::Result<Vec<u8>> {
        let end = pos.saturating_add(len).min(self.len);
        if end.saturating_sub(pos) <= MOST {
            return self.at(pos, len).map(<[u8]>::to_vec);
        }
        let mut data = vec![0; (end - pos) as usize];
        let got = self.request(pos, &mut data)?;
        data.truncate(got);
        Ok(data)
    }

    fn holds(&self, start: u64, end: u64) -> bool {
        start >= self.start && end <= self.start + self.part.len() as u64
    }

    /// Read what lies from `pos` to `end`, and along with it what is expected close behind.
    fn read_part(&mut self, pos: u64, end: u64) -> io::Result<()> {
        let last = self.len.saturating_sub(END);
        let (start, mut to) = if pos >= last { (last, self.len) } else { (pos, end.max(pos + LEAST)) };
        for &(from, until) in self.expected.iter().filter(|(_, until)| *until > pos) {
            if from > to.saturating_add(GAP) || until > start + MOST {
                break;
            }
            to = to.max(until);
        }
        // A bad sector in what nobody asked for costs nothing but time.
        self.load(start, to).or_else(|_| self.load(pos, end))
    }

    /// Have the part from `start` to `end` in memory.
    fn load(&mut self, start: u64, end: u64) -> io::Result<()> {
        let mut part = std::mem::take(&mut self.part);
        // No more than there is, whatever an archive's headers claim: a failed allocation ends
        // the process.
        part.resize(end.min(self.len).saturating_sub(start) as usize, 0);
        let got = self.request(start, &mut part)?;
        part.truncate(got);
        (self.part, self.start) = (part, start);
        Ok(())
    }

    /// Fill `out` with what the file has from `pos` on: how much that was.
    fn request(&mut self, pos: u64, out: &mut [u8]) -> io::Result<usize> {
        #[cfg(test)]
        {
            let end = pos + out.len() as u64;
            self.seen.requests.push((pos, end));
            if self.seen.bad.is_some_and(|bad| (pos..end).contains(&bad)) {
                return Err(io::Error::other("bad sector"));
            }
        }
        self.file.seek(SeekFrom::Start(pos))?;
        let mut got = 0;
        while got < out.len() {
            match self.file.read(&mut out[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(got)
    }
}

impl Read for Source {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        // First what is in memory of it.
        let held = if self.pos < self.start { 0 } else { (self.start + self.part.len() as u64).saturating_sub(self.pos) };
        let len = if held > 0 { held.min(out.len() as u64) } else { out.len() as u64 };
        let data = self.at(self.pos, len)?;
        let n = data.len();
        out[..n].copy_from_slice(data);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Source {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(pos) => Some(pos),
            SeekFrom::Current(by) => self.pos.checked_add_signed(by),
            SeekFrom::End(by) => self.len.checked_add_signed(by),
        };
        self.pos = pos.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// How many requests `f` has made.
    pub(crate) fn requests(f: &Source) -> usize {
        f.seen.requests.len()
    }

    /// How much of the file they were for.
    pub(crate) fn bytes(f: &Source) -> u64 {
        f.seen.requests.iter().map(|(start, end)| end - start).sum()
    }

    /// `len` bytes that do not repeat soon and that no packer makes smaller; others for each `seed`.
    pub(crate) fn noise(seed: u32, len: usize) -> Vec<u8> {
        let mut x = seed.wrapping_mul(2_654_435_761) | 1;
        let xorshift = |_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 11) as u8
        };
        (0..len).map(xorshift).collect()
    }

    fn file(len: usize) -> (tempfile::TempDir, std::path::PathBuf, Vec<u8>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.bin");
        let data = noise(1, len);
        std::fs::write(&path, &data).unwrap();
        (dir, path, data)
    }

    pub(crate) const KB: u64 = 1 << 10;
    pub(crate) const MB: u64 = 1 << 20;

    #[test]
    fn a_source_gives_what_the_file_has() {
        let (_dir, path, data) = file(700_000);
        let mut f = Source::open(&path).unwrap();
        assert_eq!(f.size(), 700_000);
        f.expect(vec![(300_000, 350_000), (1000, 60_000), (340_000, 420_000), (690_000, 9_000_000)]);
        for (pos, len) in [(0, 10), (5, 40_000), (39_000, 500), (699_990, 10), (699_990, 500), (300_000, 100_000), (0, 700_000), (700_000, 1), (u64::MAX, 5), (3, 0)] {
            let end = pos.saturating_add(len).min(700_000) as usize;
            let there = data.get(pos.min(700_000) as usize..end).unwrap_or_default();
            assert!(f.at(pos, len).unwrap() == there, "{pos} {len}");
            assert!(f.own(pos, len).unwrap() == there, "{pos} {len}, to keep");
        }
        assert!(f.own(20, u64::MAX).unwrap() == data[20..], "no more than there is");
        assert!(Source::open(&path.with_extension("none")).is_err());

        // In order, and from here and there, as a decoder reads.
        let mut f = Source::open(&path).unwrap();
        let mut all = Vec::new();
        f.read_to_end(&mut all).unwrap();
        assert!(all == data);
        let mut place = 1u64;
        for k in 0..400u64 {
            place = place.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(k);
            let (pos, len) = (place % 700_000, place >> 48);
            assert_eq!(f.seek(SeekFrom::Start(pos)).unwrap(), pos);
            let mut out = vec![0; len as usize];
            let n = f.read(&mut out).unwrap();
            assert!(n > 0 || len == 0, "{pos} {len}");
            assert!(out[..n] == data[pos as usize..][..n], "{pos} {len}");
            assert_eq!(f.stream_position().unwrap(), pos + n as u64);
        }
        assert_eq!(f.seek(SeekFrom::End(-5)).unwrap(), 699_995);
        let mut end = Vec::new();
        f.read_to_end(&mut end).unwrap();
        assert_eq!(end, data[699_995..]);
        assert!(f.seek(SeekFrom::Current(-700_001)).is_err());
        f.seek(SeekFrom::Start(u64::MAX)).unwrap();
        assert_eq!(f.read(&mut [0; 4]).unwrap(), 0, "past the end");
    }

    #[test]
    fn what_is_expected_is_read_together() {
        let (_dir, path, _) = file((40 * MB) as usize);
        let mut f = Source::open(&path).unwrap();
        // The catalog, at the end.
        f.at(40 * MB - 22, 22).unwrap();
        f.at(40 * MB - 100 * KB, 90 * KB).unwrap();
        // Two that touch, one a little further on, one too far away; one that no longer fits,
        // which begins the next request; and one larger than a request.
        let places = [(MB, 2 * MB), (2 * MB, 3 * MB), (3 * MB + 200 * KB, 4 * MB), (5 * MB, 9 * MB), (9 * MB, 14 * MB), (14 * MB, 30 * MB)];
        f.expect(places.to_vec());
        for (start, end) in places {
            f.at(start, 30).unwrap();
            f.at(start + 30, end - start - 30).unwrap();
        }
        let wanted = [
            (40 * MB - 128 * KB, 40 * MB),
            (MB, 4 * MB),
            (5 * MB, 9 * MB),
            (9 * MB, 14 * MB),
            (14 * MB, 14 * MB + 16 * KB),
            (14 * MB + 30, 30 * MB),
        ];
        assert_eq!(f.seen.requests, wanted);

        // Read in order, piece by piece.
        let mut f = Source::open(&path).unwrap();
        f.expect(vec![(0, 8 * MB), (8 * MB, 16 * MB), (16 * MB, 17 * MB)]);
        let mut some = vec![0; 60_000];
        while f.stream_position().unwrap() < 17 * MB {
            f.read_exact(&mut some).unwrap();
        }
        assert_eq!(f.seen.requests[..3], [(0, 8 * MB), (8 * MB, 16 * MB), (16 * MB, 17 * MB)]);
        assert_eq!(requests(&f), 4, "and a little past what was expected");
    }

    #[test]
    fn a_bad_sector_beside_what_is_wanted_does_no_harm() {
        let (_dir, path, data) = file((2 * MB) as usize);
        let mut f = Source::open(&path).unwrap();
        f.seen.bad = Some(MB);
        f.expect(vec![(MB - 100, MB - 10), (MB + 10, MB + 100)]);
        assert!(f.at(MB - 100, 90).unwrap() == &data[MB as usize - 100..MB as usize - 10]);
        assert!(f.at(MB + 10, 90).unwrap() == &data[MB as usize + 10..MB as usize + 100]);
        assert!(f.at(MB - 5, 10).is_err() && f.own(MB - 5, 10).is_err());
        assert!(f.at(MB + 10, 90).unwrap() == &data[MB as usize + 10..MB as usize + 100], "and it reads on");
    }
}
