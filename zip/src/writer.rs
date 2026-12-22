// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use miniz_oxide::{
    DataFormat, MZFlush, MZStatus,
    deflate::{CompressorOxide, stream::deflate},
};
use std::{collections::BTreeSet, io::Write};

fn state() -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, "invalid ZIP writer operation")
}

fn record(entry: &Entry, central: bool) -> Vec<u8> {
    let name = entry.name.len() as u16;
    let mut h = if central {
        zip_emit::central(
            entry.flags,
            entry.method,
            entry.crc,
            entry.packed,
            entry.size,
            name,
            entry.comment.len() as u16,
            entry.is_dir(),
            entry.start,
        )
    } else {
        zip_emit::local(entry.flags, entry.method, name)
    };
    h.extend(entry.name.as_bytes());
    if central {
        h.extend(&entry.comment);
    }
    h
}

struct Encoder {
    state: CompressorOxide,
    pending: Vec<u8>,
}

impl Encoder {
    fn new() -> Self {
        Self {
            state: CompressorOxide::new(DataFormat::Raw),
            pending: Vec::with_capacity(8192),
        }
    }
}

/// Forward-only writer. The sink starts at logical offset zero. An I/O
/// error poisons the writer. Finish explicitly and flush the returned sink.
pub struct ZipWriter<W> {
    inner: W,
    limits: Limits,
    budget: Budget,
    comment: Vec<u8>,
    seen: BTreeSet<String>,
    entries: Vec<Entry>,
    open: Option<Entry>,
    encoder: Option<Encoder>,
    register: u32,
    pos: u64,
    failed: bool,
}

impl<W: Write> ZipWriter<W> {
    pub fn new_stream(inner: W, limits: Limits, comment: &[u8]) -> io::Result<Self> {
        if comment.len() > 65535 {
            return Err(limit());
        }
        let mut budget = Budget::new(limits.total_bytes, limits.metadata_bytes);
        charge(&mut budget, 0, comment.len() as u64)?;
        Ok(Self {
            inner,
            limits,
            budget,
            comment: comment.to_vec(),
            seen: BTreeSet::new(),
            entries: vec![],
            open: None,
            encoder: None,
            register: zip_crc::begin(),
            pos: 0,
            failed: false,
        })
    }

    fn emit(&mut self, data: &[u8]) -> io::Result<()> {
        self.failed = true;
        let next = advance(self.pos, data.len() as u64, u32::MAX as u64)?;
        self.inner.write_all(data)?;
        self.pos = next;
        self.failed = false;
        Ok(())
    }

    /// Drain output from earlier successful writes before accepting a
    /// new input prefix. A partial sink failure poisons the whole archive.
    fn drain_pending(&mut self) -> io::Result<()> {
        if let Some(enc) = self.encoder.as_mut() {
            if !enc.pending.is_empty() {
                self.failed = true;
                let next = advance(self.pos, enc.pending.len() as u64, u32::MAX as u64)?;
                self.inner.write_all(&enc.pending)?;
                self.pos = next;
                enc.pending.clear();
                self.failed = false;
            }
        }
        Ok(())
    }

    fn marker(&mut self, mode: MZFlush) -> io::Result<()> {
        self.drain_pending()?;
        while let Some(enc) = self.encoder.as_mut() {
            if enc.state.flush_complete(mode) {
                break;
            }
            self.failed = true;
            enc.pending.resize(8192, 0);
            let result = deflate(&mut enc.state, &[], &mut enc.pending, mode);
            let terminal = result.status.map_err(|_| invalid())? == MZStatus::StreamEnd;
            if terminal != (mode == MZFlush::Finish && enc.state.flush_complete(mode))
                || (result.bytes_written == 0 && !enc.state.flush_complete(mode))
            {
                return Err(invalid());
            }
            enc.pending.truncate(result.bytes_written);
            self.failed = false;
            self.drain_pending()?;
        }
        Ok(())
    }

    fn begin(
        &mut self,
        name: &str,
        comment: &[u8],
        directory: bool,
        method: u16,
    ) -> io::Result<()> {
        if self.failed || name.ends_with('/') != directory || self.seen.contains(name) {
            return Err(state());
        }
        label(name.as_bytes(), 2048)?;
        std::str::from_utf8(comment).map_err(|_| state())?;
        if self.seen.len() >= self.limits.entries.min(65534) as usize || comment.len() > 65535 {
            return Err(limit());
        }
        let metadata = (name.len() * 2 + comment.len()) as u64;
        charge(&mut self.budget, 0, metadata)?;
        self.finish_file()?;
        let flags = if directory { 2048 } else { 2056 };
        let entry = Entry {
            name: name.to_owned(),
            comment: comment.to_vec(),
            flags,
            crc: 0,
            method,
            packed: 0,
            size: 0,
            start: self.pos as u32,
            payload: self.pos + 30 + name.len() as u64,
        };
        self.emit(&record(&entry, false))?;
        self.seen.insert(name.to_owned());
        if directory {
            self.entries.push(entry);
        } else {
            self.encoder = (method == 8).then(Encoder::new);
            self.open = Some(entry);
            self.register = zip_crc::begin();
        }
        Ok(())
    }
    pub fn start_file(&mut self, name: &str, comment: &[u8]) -> io::Result<()> {
        self.begin(name, comment, false, 0)
    }
    /// Stream a ZIP method 8 member using raw DEFLATE.
    pub fn start_deflated_file(&mut self, name: &str, comment: &[u8]) -> io::Result<()> {
        self.begin(name, comment, false, 8)
    }
    /// Supply a label ending in a slash.
    pub fn add_directory(&mut self, name: &str, comment: &[u8]) -> io::Result<()> {
        self.begin(name, comment, true, 0)
    }
    pub fn finish_file(&mut self) -> io::Result<()> {
        if self.failed {
            return Err(state());
        }
        self.marker(MZFlush::Finish)?;
        self.encoder = None;
        if let Some(mut entry) = self.open.take() {
            entry.packed = (self.pos - entry.payload) as u32;
            entry.crc = zip_crc::finish(self.register);
            self.emit(&zip_data::encode(entry.crc, entry.packed, entry.size))?;
            self.entries.push(entry);
        }
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<W> {
        self.finish_file()?;
        let start = self.pos;
        let count = self.entries.len() as u16;
        for entry in std::mem::take(&mut self.entries) {
            self.emit(&record(&entry, true))?;
        }
        let mut tail = zip_emit::end(
            count,
            (self.pos - start) as u32,
            start as u32,
            self.comment.len() as u16,
        );
        tail.extend(&self.comment);
        // Reject any later plausible end record. Otherwise the reader
        // could prefer an embedded signature over the footer we wrote.
        for (i, sig) in tail.windows(4).enumerate().skip(1) {
            if sig == b"PK\x05\x06"
                && zip_layout::end(&tail[i..], self.pos + i as u64, u16::MAX).is_some()
            {
                return Err(invalid());
            }
        }
        self.emit(&tail)?;
        Ok(self.inner)
    }
}

impl<W: Write> Write for ZipWriter<W> {
    fn write(&mut self, xs: &[u8]) -> io::Result<usize> {
        if self.failed {
            return Err(state());
        }
        let entry = self.open.as_ref().ok_or_else(state)?;
        if xs.is_empty() {
            return Ok(0);
        }
        // Budget preflight covers the offered slice, even on short writes.
        zip_budget::grow(entry.size, xs.len(), self.limits.member_bytes).ok_or_else(limit)?;
        if xs.len() as u64 > self.budget.remaining().0 {
            return Err(limit());
        }
        let n = if self.encoder.is_some() {
            // Drain any queued output before the first accepted byte.
            // No sink I/O occurs after an input prefix has been accepted.
            loop {
                self.drain_pending()?;
                let enc = self.encoder.as_mut().expect("active encoder");
                self.failed = true;
                enc.pending.resize(8192, 0);
                let r = deflate(&mut enc.state, xs, &mut enc.pending, MZFlush::None);
                if r.status != Ok(MZStatus::Ok)
                    || r.bytes_consumed > xs.len()
                    || r.bytes_written > enc.pending.len()
                    || (r.bytes_consumed == 0 && r.bytes_written == 0)
                {
                    return Err(invalid());
                }
                enc.pending.truncate(r.bytes_written);
                if r.bytes_consumed != 0 {
                    break r.bytes_consumed;
                }
            }
        } else {
            // A single Stored write commits exactly the accepted prefix.
            advance(self.pos, xs.len() as u64, u32::MAX as u64)?;
            self.failed = true;
            match self.inner.write(xs) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) if n <= xs.len() => {
                    self.pos += n as u64;
                    n
                }
                Ok(_) => return Err(invalid()),
                Err(e) => {
                    self.failed = e.kind() != ErrorKind::Interrupted;
                    return Err(e);
                }
            }
        };
        let entry = self.open.as_mut().expect("active file");
        // Both checks below follow from preflight and n <= xs.len().
        entry.size = zip_budget::grow(entry.size, n, self.limits.member_bytes).expect("preflight");
        assert!(self.budget.charge(n as u64, 0));
        self.register = zip_crc::update(self.register, &xs[..n]);
        self.failed = false;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.failed {
            return Err(state());
        }
        self.marker(MZFlush::Sync)?;
        self.failed = true;
        self.inner.flush()?;
        self.failed = false;
        Ok(())
    }
}
