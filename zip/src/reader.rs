// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::{
    collections::BTreeMap,
    io::{Read, Seek, SeekFrom},
};

pub struct ZipArchive<R> {
    reader: R,
    entries: Vec<Entry>,
    names: BTreeMap<String, usize>,
    comment: Vec<u8>,
}

pub struct ZipFile<'a, R> {
    source: &'a mut R,
    info: &'a Entry,
    left: u64,
    crc: u32,
    verified: bool,
    failed: bool,
}

fn seek(r: &mut impl Seek, pos: u64) -> io::Result<()> {
    if r.seek(SeekFrom::Start(pos))? == pos {
        Ok(())
    } else {
        Err(invalid())
    }
}
fn bytes(r: &mut impl Read, len: u16) -> io::Result<Vec<u8>> {
    let mut xs = vec![0; len as usize];
    r.read_exact(&mut xs)?;
    Ok(xs)
}
fn extra(r: &mut impl Read, len: u16) -> io::Result<()> {
    let buf = bytes(r, len)?;
    let mut xs = buf.as_slice();
    while !xs.is_empty() {
        let (_, n) = zip_header::extra(xs).ok_or_else(invalid)?;
        xs = &xs[n..];
    }
    Ok(())
}

impl<R: Read + Seek> ZipArchive<R> {
    /// Read the directory, validate every local record and descriptor, and
    /// build an index. The last structurally valid end candidate wins.
    /// Archives must start at byte zero. Overlaps, gaps,
    /// duplicate labels and unsupported methods are rejected.
    pub fn new(mut reader: R, limits: Limits) -> io::Result<Self> {
        let len = reader.seek(SeekFrom::End(0))?;
        if !(22..0xffffffff).contains(&len) {
            return Err(invalid());
        }
        let size = len.min(65535 + 22);
        // A bulk 65,557-byte tail read could include entire member bodies.
        // Start at the minimum record width and extend one byte at a time.
        let mut tail = vec![0; size as usize];
        let mut i = tail.len() - 22;
        let mut pos = len - 22;
        seek(&mut reader, pos)?;
        reader.read_exact(&mut tail[i..])?;
        let (end, count, directory) = loop {
            if &tail[i..i + 4] == b"PK\x05\x06" {
                if let Some((count, start)) = zip_layout::end(&tail[i..], pos, u16::MAX) {
                    break (pos, count, start as u64);
                }
            }
            if i == 0 {
                return Err(invalid());
            }
            i -= 1;
            pos -= 1;
            seek(&mut reader, pos)?;
            reader.read_exact(&mut tail[i..i + 1])?;
        };
        if count > limits.entries {
            return Err(limit());
        }
        let mut budget = Budget::new(limits.total_bytes, limits.metadata_bytes);
        let comment = &tail[i + 22..];
        charge(&mut budget, 0, comment.len() as u64)?;
        let mut pos = directory;
        seek(&mut reader, directory)?;
        let mut entries = Vec::with_capacity(count as usize);
        let mut names = BTreeMap::new();
        for _ in 0..count {
            pos = advance(pos, 46, end)?;
            let mut h = [0; 46];
            reader.read_exact(&mut h)?;
            let (flags, method, crc, packed, size) =
                zip_header::fields(&h, true).ok_or_else(invalid)?;
            if !zip_data::allowed(flags, method, packed, size, false) {
                return Err(invalid());
            }
            let (n, x, c, start) = zip_header::central(&h).ok_or_else(invalid)?;
            let meta = n as u64 + x as u64 + c as u64;
            pos = advance(pos, meta, end)?;
            if size as u64 > limits.member_bytes {
                return Err(limit());
            }
            charge(&mut budget, size as u64, meta)?;
            let name = label(&bytes(&mut reader, n)?, flags)?.to_owned();
            if (name.ends_with('/') && size != 0)
                || names.insert(name.clone(), entries.len()).is_some()
            {
                return Err(invalid());
            }
            extra(&mut reader, x)?;
            let comment = bytes(&mut reader, c)?;
            if flags & 2048 != 0 {
                std::str::from_utf8(&comment).map_err(|_| invalid())?;
            }
            entries.push(Entry {
                name,
                flags,
                crc,
                size,
                start,
                payload: 0,
                comment,
            });
        }
        if pos != end {
            return Err(invalid());
        }
        // A central directory can list records in a different order from
        // their physical layout. Retain both orders, without merging names.
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_unstable_by_key(|&j| entries[j].start);
        let mut boundary = directory;
        for j in order.into_iter().rev() {
            let item = &mut entries[j];
            let start = item.header_start();
            let fixed = advance(start, 30, boundary)?;
            seek(&mut reader, start)?;
            let mut h = [0; 30];
            reader.read_exact(&mut h)?;
            let (f, m, c, p, s) = zip_header::fields(&h, false).ok_or_else(invalid)?;
            if f != item.flags
                || m != 0
                || !zip_data::local(f, c, p, s, item.crc, item.size, item.size)
            {
                return Err(invalid());
            }
            let n = item.name.len() as u16;
            let x = zip_header::local(&h, n).ok_or_else(invalid)?;
            let meta = n as u64 + x as u64;
            item.payload = advance(fixed, meta, boundary)?;
            charge(&mut budget, 0, meta)?;
            if bytes(&mut reader, n)? != item.name.as_bytes() {
                return Err(invalid());
            }
            extra(&mut reader, x)?;
            let (offset, width) =
                zip_layout::between(item.payload, item.size, boundary, item.uses_descriptor())
                    .ok_or_else(invalid)?;
            if width != 0 {
                seek(&mut reader, offset)?;
                let mut d = [0; 16];
                reader.read_exact(&mut d[..width])?;
                if !zip_data::descriptor(&d[..width], item.crc, item.size, item.size) {
                    return Err(invalid());
                }
            }
            boundary = start;
        }
        if boundary != 0 {
            return Err(invalid());
        }
        Ok(Self {
            reader,
            entries,
            names,
            comment: comment.to_vec(),
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn comment(&self) -> &[u8] {
        &self.comment
    }
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn into_inner(self) -> R {
        self.reader
    }
    pub fn by_name(&mut self, name: &str) -> io::Result<ZipFile<'_, R>> {
        let i = *self.names.get(name).ok_or(ErrorKind::NotFound)?;
        self.by_index(i)
    }
    pub fn by_index(&mut self, i: usize) -> io::Result<ZipFile<'_, R>> {
        let info = self.entries.get(i).ok_or(ErrorKind::NotFound)?;
        seek(&mut self.reader, info.payload)?;
        Ok(ZipFile {
            source: &mut self.reader,
            info,
            left: info.size(),
            crc: zip_crc::begin(),
            verified: false,
            failed: false,
        })
    }
    pub fn verify_all(&mut self) -> io::Result<()> {
        for i in 0..self.len() {
            self.by_index(i)?.finish()?;
        }
        Ok(())
    }
}

impl<R> std::ops::Deref for ZipFile<'_, R> {
    type Target = Entry;
    fn deref(&self) -> &Entry {
        self.info
    }
}
impl<R: Read> ZipFile<'_, R> {
    /// True only after the caller has observed a successful EOF check.
    pub fn verified(&self) -> bool {
        self.verified
    }
    /// Drain this member and verify its checksum.
    pub fn finish(mut self) -> io::Result<()> {
        let mut buf = [0; 8192];
        loop {
            match self.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => (),
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}
impl<R: Read> Read for ZipFile<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.failed {
            return Err(invalid());
        }
        if out.is_empty() || self.verified {
            return Ok(0);
        }
        if self.left == 0 {
            if zip_crc::finish(self.crc) != self.info.crc {
                self.failed = true;
                return Err(invalid());
            }
            self.verified = true;
            return Ok(0);
        }
        let cap = out.len().min(self.left as usize);
        let n = self.source.read(&mut out[..cap])?;
        if n == 0 || n > cap {
            self.failed = true;
            return Err(ErrorKind::UnexpectedEof.into());
        }
        self.crc = zip_crc::update(self.crc, &out[..n]);
        self.left -= n as u64;
        Ok(n)
    }
}
