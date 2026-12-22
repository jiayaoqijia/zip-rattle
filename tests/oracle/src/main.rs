// SPDX-License-Identifier: GPL-3.0-only
//! Independent archives. These byte labels never reach a filesystem.
use std::io::{self, Cursor, Read, Seek, Write};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::FullFileOptions};

fn populate<W: Write + Seek>(w: &mut ZipWriter<W>, seed: usize) {
    if seed == 0 {
        return;
    }
    let comment = if seed == 32 {
        "C".repeat(65535)
    } else {
        format!("note {seed}")
    };
    w.set_comment(comment).unwrap();
    w.add_directory("folder/", FullFileOptions::default())
        .unwrap();
    for (j, n) in [
        0,
        1,
        29,
        30,
        513,
        seed * 19,
        if seed == 32 { 32769 } else { 261 },
    ]
    .into_iter()
    .enumerate()
    {
        let name = if j == 3 {
            "données/東京".to_owned()
        } else {
            format!("folder/{j}-{}", "x".repeat(seed))
        };
        let mut opts = FullFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .with_file_comment(format!("item {j}"));
        if seed % 2 == 1 {
            opts = opts.with_alignment(64);
        }
        w.start_file(name, opts).unwrap();
        let data: Vec<u8> = (0..n).map(|i| (seed * 5 + i * 31 + j) as u8).collect();
        for chunk in data.chunks(67) {
            w.write_all(chunk).unwrap();
        }
    }
}

fn number(out: &mut Vec<u8>, n: u64) {
    out.extend(u32::try_from(n).unwrap().to_le_bytes());
}
fn blob(out: &mut Vec<u8>, data: &[u8]) {
    number(out, data.len() as u64);
    out.extend(data);
}

fn describe(bytes: &[u8], positions: bool) -> Vec<u8> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = vec![];
    blob(&mut out, zip.comment());
    number(&mut out, zip.len() as u64);
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let name = file.name_raw().to_vec();
        assert_eq!(file.name().unwrap().as_bytes(), name);
        blob(&mut out, &name);
        blob(&mut out, file.comment_raw());
        assert_eq!(file.compression(), CompressionMethod::Stored);
        number(&mut out, file.crc32() as u64);
        if positions {
            number(&mut out, file.header_start());
            number(&mut out, file.data_start().unwrap());
        }
        assert_eq!(file.is_dir(), name.ends_with(b"/"));
        let mut content = vec![];
        file.read_to_end(&mut content).unwrap();
        assert_eq!(file.size(), content.len() as u64);
        assert_eq!(file.size(), file.compressed_size());
        blob(&mut out, &content);
        drop(file);
        let mut again = vec![];
        zip.by_name(std::str::from_utf8(&name).unwrap())
            .unwrap()
            .read_to_end(&mut again)
            .unwrap();
        assert_eq!(again, content);
    }
    out
}

fn original(seed: usize, stream: bool) -> Vec<u8> {
    if stream {
        let mut w = ZipWriter::new_stream(Vec::new());
        populate(&mut w, seed);
        w.finish().unwrap().into_inner()
    } else {
        let mut w = ZipWriter::new(Cursor::new(Vec::new()));
        populate(&mut w, seed);
        w.finish().unwrap().into_inner()
    }
}

fn main() {
    let check = std::env::args().nth(1).as_deref() == Some("check");
    let mut dst = io::BufWriter::new(io::stdout().lock());
    let mut src = io::stdin().lock();
    let mut count = 0;
    for seed in 0..=32 {
        for stream in [false, true] {
            let wire = original(seed, stream);
            if check {
                let mut len = [0; 4];
                src.read_exact(&mut len).unwrap();
                let n = u32::from_le_bytes(len) as usize;
                assert!(n < 200000);
                let mut rebuilt = vec![0; n];
                src.read_exact(&mut rebuilt).unwrap();
                assert_eq!(describe(&wire, false), describe(&rebuilt, false));
            } else {
                let mut record = vec![];
                blob(&mut record, &wire);
                record.extend(describe(&wire, true));
                dst.write_all(&record).unwrap();
            }
            count += 1;
        }
    }
    if check {
        assert_eq!(src.read(&mut [0]).unwrap(), 0);
        writeln!(dst, "upstream ZIP readback {count} passed, 0 failed").unwrap();
    }
    dst.flush().unwrap();
}
