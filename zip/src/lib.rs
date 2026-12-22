// SPDX-License-Identifier: GPL-3.0-only
//! Strict ZIP32 archive I/O. Names are opaque UTF-8 labels, never paths.
//! Structural checks happen at open. Read each member to EOF or call
//! finish to verify its payload. Dropping a member skips verification.
#![forbid(unsafe_code)]
use std::io::{self, ErrorKind};
use zip_budget::Budget;

mod reader;
mod writer;
pub use reader::{ZipArchive, ZipFile};
pub use writer::ZipWriter;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub entries: u16,
    pub member_bytes: u64,
    pub total_bytes: u64,
    /// Sum of variable name, extra and comment lengths on the wire.
    pub metadata_bytes: u64,
}

#[derive(Debug)]
pub struct Entry {
    name: String,
    comment: Vec<u8>,
    flags: u16,
    crc: u32,
    method: u16,
    packed: u32,
    size: u32,
    start: u32,
    payload: u64,
}

impl Entry {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn comment_raw(&self) -> &[u8] {
        &self.comment
    }
    pub fn crc32(&self) -> u32 {
        self.crc
    }
    /// ZIP method number, 0 for Stored or 8 for DEFLATE.
    pub fn method(&self) -> u16 {
        self.method
    }
    pub fn compressed_size(&self) -> u64 {
        self.packed as u64
    }
    pub fn size(&self) -> u64 {
        self.size as u64
    }
    pub fn header_start(&self) -> u64 {
        self.start as u64
    }
    pub fn data_start(&self) -> u64 {
        self.payload
    }
    pub fn is_dir(&self) -> bool {
        self.name.ends_with('/')
    }
    pub fn uses_descriptor(&self) -> bool {
        self.flags & 8 != 0
    }
}

fn invalid() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        "malformed or unsupported ZIP32 record",
    )
}
fn limit() -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, "ZIP budget exceeded")
}
fn advance(pos: u64, n: u64, end: u64) -> io::Result<u64> {
    zip_layout::advance(pos, n, end).ok_or_else(invalid)
}
fn charge(b: &mut Budget, plain: u64, meta: u64) -> io::Result<()> {
    if b.charge(plain, meta) {
        Ok(())
    } else {
        Err(limit())
    }
}
fn label(xs: &[u8], flags: u16) -> io::Result<&str> {
    if xs.is_empty()
        || xs.len() > u16::MAX as usize
        || xs.contains(&0)
        || xs.ends_with(b"\\")
        || (flags & 2048 == 0 && !xs.is_ascii())
    {
        return Err(invalid());
    }
    std::str::from_utf8(xs).map_err(|_| invalid())
}
