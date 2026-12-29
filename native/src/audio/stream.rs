// a song downloaded into memory a chunk at a time or read straight from disk for local files

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

// caps upfront vector reserve so huge lossless streams grow gradually instead of spiking ram at once
const MAX_RESERVE_BYTES: usize = 8 * 1024 * 1024;
const LIVE_TRIM_THRESHOLD: usize = 2 * 1024 * 1024;

#[derive(Default)]
struct Bytes {
    data: Vec<u8>,
    // the whole file's size, once the first answer says it
    total: Option<u64>,
    done: bool,
    failed: bool,
    // the player moved on, so the download stops and a decoder waiting on it lets go
    dropped: bool,
    // live radio streams aren't seekable and drop consumed prefix bytes to bound RAM
    live: bool,
    base_offset: u64,
}

enum Backing {
    Memory { bytes: Mutex<Bytes>, arrived: Condvar },
    File { path: PathBuf, len: u64 },
}

pub struct StreamBuffer {
    backing: Backing,
}

impl Default for StreamBuffer {
    fn default() -> Self {
        Self { backing: Backing::Memory { bytes: Mutex::new(Bytes::default()), arrived: Condvar::new() } }
    }
}

impl StreamBuffer {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn new_live() -> Arc<Self> {
        let mut b = Bytes::default();
        b.live = true;
        Arc::new(Self {
            backing: Backing::Memory {
                bytes: Mutex::new(b),
                arrived: Condvar::new(),
            },
        })
    }

    pub fn is_live(&self) -> bool {
        match &self.backing {
            Backing::Memory { bytes, .. } => bytes.lock().map(|b| b.live).unwrap_or(false),
            Backing::File { .. } => false,
        }
    }

    // streams a local audio file straight from disk so large flac files never sit in ram
    pub fn from_file(path: PathBuf) -> Option<Arc<Self>> {
        let len = std::fs::metadata(&path).ok()?.len();
        Some(Arc::new(Self { backing: Backing::File { path, len } }))
    }

    pub fn set_total(&self, total: u64) {
        if let Backing::Memory { bytes, arrived } = &self.backing {
            if let Ok(mut b) = bytes.lock() {
                b.total = Some(total);
                b.data.reserve(total.min(MAX_RESERVE_BYTES as u64) as usize);
            }
            arrived.notify_all();
        }
    }

    pub fn push(&self, chunk: &[u8]) {
        if let Backing::Memory { bytes, arrived } = &self.backing {
            if let Ok(mut b) = bytes.lock() {
                b.data.extend_from_slice(chunk);
            }
            arrived.notify_all();
        }
    }

    pub fn finish(&self, ok: bool) {
        if let Backing::Memory { bytes, arrived } = &self.backing {
            if let Ok(mut b) = bytes.lock() {
                b.done = true;
                b.failed = !ok || b.dropped;
            }
            arrived.notify_all();
        }
    }

    // nobody wants this song any more, without it a decoder stuck waiting on a slow download ignores every song after it
    pub fn abandon(&self) {
        if let Backing::Memory { bytes, arrived } = &self.backing {
            if let Ok(mut b) = bytes.lock() {
                b.dropped = true;
                b.done = true;
                b.failed = true;
                b.data.clear();
                b.data.shrink_to_fit();
            }
            arrived.notify_all();
        }
    }

    pub fn dropped(&self) -> bool {
        match &self.backing {
            Backing::Memory { bytes, .. } => bytes.lock().map(|b| b.dropped).unwrap_or(true),
            Backing::File { .. } => false,
        }
    }

    pub fn failed(&self) -> bool {
        match &self.backing {
            Backing::Memory { bytes, .. } => bytes.lock().map(|b| b.failed).unwrap_or(true),
            Backing::File { .. } => false,
        }
    }

    // enough of the song is here to start it without waiting on the network
    pub fn has_enough(&self, bytes_needed: usize) -> bool {
        match &self.backing {
            Backing::Memory { bytes, .. } => bytes
                .lock()
                .map(|b| b.done && !b.failed || b.base_offset as usize + b.data.len() >= bytes_needed)
                .unwrap_or(false),
            Backing::File { .. } => true,
        }
    }

    // how far the download got, so a dropped connection can pick up from there
    pub fn len(&self) -> u64 {
        match &self.backing {
            Backing::Memory { bytes, .. } => bytes.lock().map(|b| b.base_offset + b.data.len() as u64).unwrap_or(0),
            Backing::File { len, .. } => *len,
        }
    }
}

enum ReaderSource {
    Memory { buffer: Arc<StreamBuffer>, pos: u64 },
    File { file: File, len: u64 },
    Broken,
}

// the decoder's view of the buffer, reads wait for bytes that haven't arrived yet
pub struct Reader {
    source: ReaderSource,
}

impl Reader {
    pub fn new(buffer: Arc<StreamBuffer>) -> Self {
        let source = match &buffer.backing {
            Backing::Memory { .. } => ReaderSource::Memory { buffer, pos: 0 },
            Backing::File { path, len } => match File::open(path) {
                Ok(file) => ReaderSource::File { file, len: *len },
                Err(_) => ReaderSource::Broken,
            },
        };
        Self { source }
    }

    fn total(&self) -> Option<u64> {
        match &self.source {
            ReaderSource::Memory { buffer, .. } => {
                let Backing::Memory { bytes, arrived } = &buffer.backing else { return None };
                let mut b = bytes.lock().ok()?;
                if b.live {
                    return None;
                }
                while b.total.is_none() && !b.done {
                    b = arrived.wait_timeout(b, Duration::from_millis(200)).ok()?.0;
                }
                b.total.or(Some(b.base_offset + b.data.len() as u64))
            }
            ReaderSource::File { len, .. } => Some(*len),
            ReaderSource::Broken => None,
        }
    }
}

impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        match &mut self.source {
            ReaderSource::Memory { buffer, pos } => {
                let Backing::Memory { bytes, arrived } = &buffer.backing else {
                    return Err(io::Error::other("the download stopped"));
                };
                let mut b = bytes.lock().map_err(|_| io::Error::other("the download stopped"))?;
                loop {
                    let avail_end = b.base_offset + b.data.len() as u64;
                    if *pos < avail_end {
                        if b.live && *pos < b.base_offset {
                            *pos = b.base_offset;
                        }
                        let start = pos.saturating_sub(b.base_offset) as usize;
                        let n = out.len().min(b.data.len() - start);
                        out[..n].copy_from_slice(&b.data[start..start + n]);
                        *pos += n as u64;
                        if b.live {
                            let consumed = pos.saturating_sub(b.base_offset) as usize;
                            if consumed >= LIVE_TRIM_THRESHOLD {
                                b.data.drain(..consumed);
                                b.base_offset += consumed as u64;
                            }
                        }
                        return Ok(n);
                    }
                    if b.failed {
                        return Err(io::Error::other("the download failed"));
                    }
                    if b.done {
                        return Ok(0);
                    }
                    b = arrived.wait_timeout(b, Duration::from_millis(200)).map_err(|_| io::Error::other("the download stopped"))?.0;
                }
            }
            ReaderSource::File { file, .. } => file.read(out),
            ReaderSource::Broken => Err(io::Error::other("couldn't open the local file")),
        }
    }
}

impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        if let ReaderSource::File { file, .. } = &mut self.source {
            return file.seek(to);
        }
        if matches!(self.source, ReaderSource::Broken) {
            return Err(io::Error::other("couldn't open the local file"));
        }
        if let ReaderSource::Memory { buffer, .. } = &self.source {
            if buffer.is_live() {
                return Err(io::Error::new(io::ErrorKind::Unsupported, "live stream isn't seekable"));
            }
        }
        let cur = match &self.source {
            ReaderSource::Memory { pos, .. } => *pos as i64,
            _ => unreachable!(),
        };
        let target = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(d) => cur + d,
            SeekFrom::End(d) => self.total().ok_or_else(|| io::Error::other("the song's size isn't known"))? as i64 + d,
        };
        if target < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before the start"));
        }
        if let ReaderSource::Memory { pos, .. } = &mut self.source {
            *pos = target as u64;
            return Ok(*pos);
        }
        unreachable!()
    }
}

impl symphonia::core::io::MediaSource for Reader {
    fn is_seekable(&self) -> bool {
        match &self.source {
            ReaderSource::Memory { buffer, .. } => !buffer.is_live(),
            _ => true,
        }
    }

    fn byte_len(&self) -> Option<u64> {
        match &self.source {
            ReaderSource::Memory { buffer, .. } if buffer.is_live() => None,
            _ => self.total(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_wait_for_bytes_still_on_their_way() {
        let buffer = StreamBuffer::new();
        buffer.set_total(6);
        buffer.push(b"abc");
        let feeder = buffer.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            feeder.push(b"def");
            feeder.finish(true);
        });
        let mut reader = Reader::new(buffer);
        let mut all = Vec::new();
        reader.read_to_end(&mut all).unwrap();
        t.join().unwrap();
        assert_eq!(all, b"abcdef");
        assert_eq!(reader.seek(SeekFrom::End(-2)).unwrap(), 4);
    }

    #[test]
    fn abandoning_wakes_a_read_still_waiting() {
        let buffer = StreamBuffer::new();
        buffer.set_total(6);
        let player = buffer.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            player.abandon();
        });
        let mut reader = Reader::new(buffer.clone());
        let mut byte = [0u8; 1];
        assert!(reader.read(&mut byte).is_err());
        t.join().unwrap();
        buffer.finish(true);
        assert!(buffer.failed() && buffer.dropped());
        assert_eq!(buffer.len(), 0);
    }

    #[test]
    fn abandoning_releases_buffered_bytes() {
        let buffer = StreamBuffer::new();
        buffer.set_total(1024);
        buffer.push(&vec![7u8; 1024]);
        assert_eq!(buffer.len(), 1024);
        buffer.abandon();
        assert_eq!(buffer.len(), 0);
        assert!(buffer.dropped() && buffer.failed());
    }

    #[test]
    fn reads_local_file_straight_from_disk() {
        let path = std::env::temp_dir().join(format!("natki-stream-test-{}.bin", std::process::id()));
        std::fs::write(&path, b"abcdef").unwrap();
        let buffer = StreamBuffer::from_file(path.clone()).expect("open file buffer");
        assert!(buffer.has_enough(1024));
        assert_eq!(buffer.len(), 6);
        let mut reader = Reader::new(buffer);
        let mut all = Vec::new();
        reader.read_to_end(&mut all).unwrap();
        assert_eq!(all, b"abcdef");
        assert_eq!(reader.seek(SeekFrom::End(-2)).unwrap(), 4);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn live_stream_is_unseekable_and_trims_consumed_prefix() {
        use symphonia::core::io::MediaSource;
        let buffer = StreamBuffer::new_live();
        assert!(buffer.is_live());
        let mut reader = Reader::new(buffer.clone());
        assert!(!reader.is_seekable());
        assert_eq!(reader.byte_len(), None);
        assert!(reader.seek(SeekFrom::Start(0)).is_err());

        let chunk = vec![42u8; LIVE_TRIM_THRESHOLD + 128];
        buffer.push(&chunk);
        buffer.finish(true);
        let mut out = Vec::new();
        reader.read_to_end(&mut out).unwrap();
        assert_eq!(out.len(), chunk.len());
        let Backing::Memory { bytes, .. } = &buffer.backing else { unreachable!() };
        let guard = bytes.lock().unwrap();
        assert!(guard.base_offset >= LIVE_TRIM_THRESHOLD as u64);
        assert!(guard.data.len() < chunk.len());
    }
}
