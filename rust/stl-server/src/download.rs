//! Reading a download. A connection that went silent (a router restarted, the other computer
//! asleep) does not end: a read on it waits for ever, and a stop request with it.

use std::io::{self, Read};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use stl_core::control::Control;

/// A download that brings nothing for this long has failed.
const SILENCE: Duration = Duration::from_secs(60);
/// The longest a download may take: the `timeout_recv_body` of those read through [`Watched`],
/// which also ends the thread of one that was given up.
pub(crate) const LONGEST: Duration = Duration::from_secs(24 * 3600);
/// How often a stop request is looked for while nothing arrives.
const LOOK: Duration = Duration::from_millis(250);

/// A download, read on a thread of its own. Reading from this fails once it brings nothing for
/// [`SILENCE`], and with "stopped" as soon as `ctl` asks to stop.
pub(crate) struct Watched<'a> {
    pieces: Receiver<io::Result<Vec<u8>>>,
    piece: io::Cursor<Vec<u8>>,
    silence: Duration,
    ctl: &'a Control,
}

impl<'a> Watched<'a> {
    pub(crate) fn new(mut from: impl Read + Send + 'static, ctl: &'a Control) -> Watched<'a> {
        let (to, pieces) = sync_channel(4);
        std::thread::spawn(move || {
            let mut buf = vec![0; 256 << 10];
            loop {
                let piece = from.read(&mut buf).map(|n| buf[..n].to_vec());
                let failed = piece.is_err();
                // (At the end it gives empty pieces until nobody takes them any more.)
                if to.send(piece).is_err() || failed {
                    return;
                }
            }
        });
        Watched { pieces, piece: io::Cursor::default(), silence: SILENCE, ctl }
    }
}

impl Read for Watched<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let since = Instant::now();
        while self.piece.position() == self.piece.get_ref().len() as u64 {
            // Not a checkpoint: a paused download would time out.
            if self.ctl.stop_requested() {
                return Err(io::Error::other("stopped"));
            }
            match self.pieces.recv_timeout(LOOK.min(self.silence)) {
                Ok(piece) => {
                    self.piece = io::Cursor::new(piece?);
                    if self.piece.get_ref().is_empty() {
                        return Ok(0);
                    }
                }
                Err(RecvTimeoutError::Timeout) if since.elapsed() < self.silence => {}
                Err(RecvTimeoutError::Timeout) => {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, format!("nothing arrived for {} seconds", self.silence.as_secs())));
                }
                Err(RecvTimeoutError::Disconnected) => return Err(io::Error::other("the download broke off")),
            }
        }
        self.piece.read(out)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use super::*;

    /// What `download` answers when the server sends part of 1000 bytes and no more, and it is
    /// asked to stop then; fails when that takes long.
    pub(crate) fn stopped_while_silent<T>(download: impl FnOnce(&str, &Control) -> T) -> T {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nsome").unwrap();
            std::thread::sleep(SILENCE);
        });
        let ctl = Control::new();
        let start = Instant::now();
        let got = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(300));
                ctl.request_stop();
            });
            download(&url, &ctl)
        });
        assert!(start.elapsed() < SILENCE / 2);
        got
    }

    #[test]
    fn a_download_arrives_whole() {
        let sent: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        let ctl = Control::new();
        let mut reader = Watched::new(io::Cursor::new(sent.clone()), &ctl);
        let mut got = Vec::new();
        reader.read_to_end(&mut got).unwrap();
        assert!(got == sent);
        assert_eq!(reader.read(&mut [0; 9]).unwrap(), 0, "still at its end");
    }

    #[test]
    fn a_silent_download_fails() {
        let (from, mut to) = io::pipe().unwrap();
        to.write_all(b"some").unwrap();
        let ctl = Control::new();
        let mut reader = Watched { silence: Duration::from_millis(100), ..Watched::new(from, &ctl) };
        let mut got = Vec::new();
        assert_eq!(reader.read_to_end(&mut got).unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(got, b"some", "what came before");
    }

    #[test]
    fn a_silent_download_can_be_stopped() {
        let (from, _to) = io::pipe().unwrap();
        let ctl = Control::new();
        let mut reader = Watched::new(from, &ctl);
        let start = Instant::now();
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(50));
                ctl.request_stop();
            });
            assert_eq!(reader.read(&mut [0; 9]).unwrap_err().to_string(), "stopped");
        });
        assert!(start.elapsed() < SILENCE / 2);
    }
}
