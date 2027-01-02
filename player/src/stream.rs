//! Sound that arrives in pieces (HLS). The pieces after a chosen moment read like one continuous file.
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use symphonia::core::io::MediaSource;

use crate::language::tr;
use crate::net::{self, Error};
use crate::work;

#[derive(Debug, Default)]
pub struct Hls {
    init: Option<String>,
    pieces: Vec<(String, f64)>,
    pub codec: &'static str,
}

fn join(base: &str, link: &str) -> String {
    if link.contains("://") {
        return link.to_owned();
    }
    let base = base.split(['?', '#']).next().unwrap_or(base);
    let root = base.find("://").and_then(|i| base[i + 3..].find('/').map(|j| i + 3 + j)).unwrap_or(base.len());
    if link.starts_with('/') { format!("{}{link}", &base[..root]) } else { format!("{}/{link}", base.rsplit_once('/').map_or(base, |b| b.0)) }
}

fn attribute<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = &line[line.find(&format!("{name}="))? + name.len() + 1..];
    match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next(),
        None => rest.split(',').next(),
    }
}

impl Hls {
    pub fn load(url: &str, saver: bool) -> Result<Hls, String> {
        if !url.starts_with("http") {
            return Err(tr("Brak strumienia audio.", "No audio stream.").into());
        }
        let text = net::text(url, 2_000_000)?;
        if !text.contains("#EXT-X-STREAM-INF") {
            return Hls::parse(&text, url);
        }
        // A list of qualities. Take the best one, or the smallest when saving data.
        let mut lines = text.lines();
        let mut choices = vec![];
        while let Some(line) = lines.next() {
            if line.starts_with("#EXT-X-STREAM-INF") {
                let rate: i64 = attribute(line, "BANDWIDTH").and_then(|b| b.parse().ok()).unwrap_or(0);
                if let Some(link) = lines.find(|l| !l.starts_with('#') && !l.trim().is_empty()) {
                    choices.push((rate, join(url, link.trim())));
                }
            }
        }
        let best = choices.into_iter().max_by_key(|(rate, _)| if saver { -rate } else { *rate }).ok_or(tr("Brak strumienia audio.", "No audio stream."))?;
        Hls::parse(&net::text(&best.1, 2_000_000)?, &best.1)
    }

    fn parse(text: &str, url: &str) -> Result<Hls, String> {
        let mut hls = Hls { codec: "AAC", ..Default::default() };
        let mut length = 0.;
        for line in text.lines().map(str::trim) {
            if let Some(info) = line.strip_prefix("#EXTINF:") {
                length = info.split(',').next().and_then(|n| n.parse().ok()).unwrap_or(0.);
            } else if line.starts_with("#EXT-X-MAP:") {
                hls.init = attribute(line, "URI").map(|link| join(url, link));
            } else if line.starts_with("#EXT-X-KEY:") && attribute(line, "METHOD") != Some("NONE") {
                return Err(tr("To nagranie jest zabezpieczone i nie można go tu odtworzyć.", "This recording is protected and cannot be played here.").into());
            } else if !line.is_empty() && !line.starts_with('#') {
                hls.pieces.push((join(url, line), length));
            }
        }
        if hls.init.is_none() {
            hls.codec = "MP3";
        }
        if hls.pieces.is_empty() { Err(tr("Brak strumienia audio.", "No audio stream.").into()) } else { Ok(hls) }
    }

    pub fn duration_ms(&self) -> i64 {
        (self.pieces.iter().map(|p| p.1).sum::<f64>() * 1000.) as i64
    }

    /// Read from the piece that contains `at_ms`. Returns the reader and the time where that piece starts.
    pub fn read_from(self: &Arc<Self>, at_ms: i64, cancel: Arc<AtomicBool>) -> (Pieces, i64) {
        let (mut first, mut start) = (0, 0.);
        while first + 1 < self.pieces.len() && ((start + self.pieces[first].1) * 1000.) as i64 <= at_ms {
            start += self.pieces[first].1;
            first += 1;
        }
        // One piece waits in the channel and one more is being fetched, about 20 seconds of sound.
        let (send, receive) = sync_channel(1);
        let (hls, stop) = (self.clone(), cancel.clone());
        work::thread("stream", move || hls.fetch(first, &send, &stop));
        (Pieces { next: Mutex::new(receive), piece: io::Cursor::new(vec![]), cancel }, (start * 1000.) as i64)
    }

    fn fetch(&self, first: usize, send: &SyncSender<Result<Vec<u8>, Error>>, cancel: &AtomicBool) {
        for url in self.init.iter().chain(self.pieces[first..].iter().map(|p| &p.0)) {
            let mut tries = 0;
            let result = loop {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                match net::bytes(url, 24_000_000) {
                    // A short loss of the network should not end the song.
                    Err(Error::Offline | Error::Status(500..)) if tries < 5 => {
                        tries += 1;
                        std::thread::sleep(Duration::from_millis(300 * tries));
                    }
                    result => break result,
                }
            };
            let failed = result.is_err();
            if send.send(result).is_err() || failed {
                return;
            }
        }
    }
}

pub struct Pieces {
    next: Mutex<Receiver<Result<Vec<u8>, Error>>>,
    piece: io::Cursor<Vec<u8>>,
    cancel: Arc<AtomicBool>,
}

impl Read for Pieces {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        loop {
            let n = self.piece.read(out)?;
            if n > 0 || out.is_empty() {
                return Ok(n);
            }
            if self.cancel.load(Ordering::Relaxed) {
                return Err(io::Error::other("cancelled"));
            }
            match self.next.get_mut().unwrap().recv_timeout(Duration::from_millis(250)) {
                Ok(Ok(data)) => self.piece = io::Cursor::new(data),
                Ok(Err(e)) => return Err(io::Error::other(e.to_string())),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return Ok(0),
            }
        }
    }
}

impl Seek for Pieces {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

impl MediaSource for Pieces {
    fn is_seekable(&self) -> bool {
        false
    }
    fn byte_len(&self) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlists_are_parsed() {
        let text = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4?a=1\"\n#EXTINF:10.0,\nseg0.m4s?x=1\n#EXTINF:4.5,\nhttps://b/seg1.m4s\n#EXT-X-ENDLIST";
        let hls = Hls::parse(text, "https://a/dir/list.m3u8?token=/z").unwrap();
        assert_eq!(hls.init.as_deref(), Some("https://a/dir/init.mp4?a=1"));
        assert_eq!(hls.pieces[0].0, "https://a/dir/seg0.m4s?x=1");
        assert_eq!((hls.pieces[1].0.as_str(), hls.duration_ms()), ("https://b/seg1.m4s", 14500));
        assert_eq!(join("https://a/x/y", "/z"), "https://a/z");
        assert!(Hls::parse("#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"x\"\n#EXTINF:1,\na", "https://a/").is_err());
    }
}
