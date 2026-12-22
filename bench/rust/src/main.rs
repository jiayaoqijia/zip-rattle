// Copyright 2026 The zip-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only

// The benchmark of bench/src/main.rs, with the crate zip and its default DEFLATE level, through flate2 and zlib-rs.
use std::hint::black_box;
use std::io::{Cursor, Read, Write};
use std::time::Instant;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const MEMBERS: usize = 16;
const SIZE: usize = 65536;
const RUNS: usize = 15;

// Text-like data: words of 2 to 9 letters from a small alphabet, so that DEFLATE has something to find.
fn data(salt: u32) -> Vec<u8> {
    let mut state: u32 = 20261223 ^ salt;
    let mut out = Vec::with_capacity(SIZE);
    while out.len() < SIZE {
        state = state.wrapping_mul(1103515245).wrapping_add(12345);
        let len = 2 + (state >> 16) % 8;
        for k in 0..len {
            if out.len() < SIZE {
                out.push(b"etaoinshrdlu"[((state >> (k % 8 + 4)) % 12) as usize]);
            }
        }
        if out.len() < SIZE {
            out.push(b' ');
        }
    }
    out
}

fn report(name: &str, best: u64) {
    let mib = (MEMBERS * SIZE) as u64;
    // nanoseconds per MiB of plain data
    let per = best * 1048576 / mib;
    println!("{:<24} {:>6}.{:02} ms per MiB", name, per / 1000000, per / 10000 % 100);
}

fn main() {
    let members: Vec<Vec<u8>> = (0..MEMBERS as u32).map(data).collect();
    for deflate in [false, true] {
        let method = if deflate { CompressionMethod::Deflated } else { CompressionMethod::Stored };
        let options = SimpleFileOptions::default().compression_method(method);
        let mut bytes = Vec::new();
        let mut best = u64::MAX;
        for _ in 0..RUNS {
            let start = Instant::now();
            let mut writer = ZipWriter::new_stream(Vec::new());
            for (i, member) in members.iter().enumerate() {
                writer.start_file(format!("m{}", i), options).unwrap();
                writer.write_all(black_box(member)).unwrap();
            }
            bytes = writer.finish().unwrap().into_inner();
            best = best.min(start.elapsed().as_nanos() as u64);
        }
        report(if deflate { "write, DEFLATE" } else { "write, Stored" }, best);
        let mut best = u64::MAX;
        let mut out = Vec::with_capacity(SIZE);
        for _ in 0..RUNS {
            let start = Instant::now();
            let mut archive = ZipArchive::new(Cursor::new(black_box(bytes.as_slice()))).unwrap();
            for i in 0..MEMBERS {
                out.clear();
                archive.by_index(i).unwrap().read_to_end(&mut out).unwrap();
                assert_eq!(out.len(), SIZE);
                black_box(&out);
            }
            best = best.min(start.elapsed().as_nanos() as u64);
        }
        report(if deflate { "read, DEFLATE" } else { "read, Stored" }, best);
        println!("{:<24} {:>8} bytes", "archive", bytes.len());
    }
}
