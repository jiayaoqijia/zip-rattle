// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::{collections::BTreeSet, io::Write};

fn state() -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, "invalid ZIP writer operation")
}

fn record(entry: &Entry, central: bool) -> Vec<u8> {
    let name = entry.name.len() as u16;
    let mut h = if central {
        zip_emit::central(
            entry.flags,
            0,
            entry.crc,
            entry.size,
            entry.size,
            name,
            entry.comment.len() as u16,
            entry.is_dir(),
            entry.start,
        )
    } else {
        zip_emit::local(entry.flags, 0, name)
    };
    h.extend(entry.name.as_bytes());
    if central {
        h.extend(&entry.comment);
    }
    h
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

    fn begin(&mut self, name: &str, comment: &[u8], directory: bool) -> io::Result<()> {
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
            size: 0,
            start: self.pos as u32,
            payload: self.pos + 30 + name.len() as u64,
        };
        self.emit(&record(&entry, false))?;
        self.seen.insert(name.to_owned());
        if directory {
            self.entries.push(entry);
        } else {
            self.open = Some(entry);
            self.register = zip_crc::begin();
        }
        Ok(())
    }
    pub fn start_file(&mut self, name: &str, comment: &[u8]) -> io::Result<()> {
        self.begin(name, comment, false)
    }
    /// Supply a label ending in a slash.
    pub fn add_directory(&mut self, name: &str, comment: &[u8]) -> io::Result<()> {
        self.begin(name, comment, true)
    }
    pub fn finish_file(&mut self) -> io::Result<()> {
        if self.failed {
            return Err(state());
        }
        if let Some(mut entry) = self.open.take() {
            entry.crc = zip_crc::finish(self.register);
            self.emit(&zip_data::encode(entry.crc, entry.size, entry.size))?;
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
        let entry = self.open.as_mut().ok_or_else(state)?;
        if xs.is_empty() {
            return Ok(0);
        }
        // Preflight the offered slice. A short write commits exactly the
        // accepted prefix. Never use write_all here because it can send
        // a prefix before reporting a later I/O error.
        zip_budget::grow(entry.size, xs.len(), self.limits.member_bytes).ok_or_else(limit)?;
        if xs.len() as u64 > self.budget.remaining().0 {
            return Err(limit());
        }
        advance(self.pos, xs.len() as u64, u32::MAX as u64)?;
        self.failed = true;
        let n = match self.inner.write(xs) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) if n <= xs.len() => n,
            Ok(_) => return Err(invalid()),
            Err(e) => {
                self.failed = e.kind() != ErrorKind::Interrupted;
                return Err(e);
            }
        };
        // Both checks below follow from preflight and n <= xs.len().
        entry.size = zip_budget::grow(entry.size, n, self.limits.member_bytes).expect("preflight");
        assert!(self.budget.charge(n as u64, 0));
        self.pos += n as u64;
        self.register = zip_crc::update(self.register, &xs[..n]);
        self.failed = false;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.failed {
            return Err(state());
        }
        self.failed = true;
        self.inner.flush()?;
        self.failed = false;
        Ok(())
    }
}
