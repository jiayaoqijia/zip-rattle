// SPDX-License-Identifier: GPL-3.0-only
use std::io::{Cursor, Read, Write};
use zip::{Limits, ZipArchive, ZipWriter};

fn main() -> std::io::Result<()> {
    let cap = Limits {
        entries: 2,
        member_bytes: 1024,
        total_bytes: 1500,
        metadata_bytes: 256,
    };
    let mut writer = ZipWriter::new_stream(Vec::new(), cap, b"sample")?;
    writer.start_file("first", b"")?;
    writer.write_all(b"skip")?;
    writer.start_file("last", b"")?;
    writer.write_all(b"par")?;
    writer.write_all(b"tial")?;
    let bytes = writer.finish()?;

    let mut archive = ZipArchive::new(Cursor::new(bytes), cap)?;
    let mut last = archive.by_name("last")?;
    let mut prefix = [0; 4];
    last.read_exact(&mut prefix)?;
    assert!(!last.verified());
    last.finish()?;
    assert_eq!(prefix, *b"part");
    archive.by_index(0)?.finish()?;
    println!("Both entries verified.");
    Ok(())
}
