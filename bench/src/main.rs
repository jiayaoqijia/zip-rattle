// Copyright 2026 The zip-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only

// Writes and reads an archive of 16 members of 64 KiB each, Stored and DEFLATE. bench/rust times the same work with
// the crate zip.
use std::hint::black_box;
use std::io::{Cursor, Read, Write};
use std::time::Instant;
use zip::{Limits, ZipArchive, ZipWriter};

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
    let cap = Limits { entries: 64, member_bytes: 1 << 20, total_bytes: 1 << 25, metadata_bytes: 1 << 16 };
    let members: Vec<Vec<u8>> = (0..MEMBERS as u32).map(data).collect();
    for deflate in [false, true] {
        let mut bytes = Vec::new();
        let mut best = u64::MAX;
        for _ in 0..RUNS {
            let start = Instant::now();
            let mut writer = match ZipWriter::new_stream(Vec::new(), cap, b"") {
                Ok(writer) => writer,
                Err(_) => return,
            };
            for (i, member) in members.iter().enumerate() {
                let name = format!("m{}", i);
                let started = if deflate { writer.start_deflated_file(&name, b"") } else { writer.start_file(&name, b"") };
                if started.is_err() || writer.write_all(black_box(member)).is_err() {
                    return;
                }
            }
            bytes = match writer.finish() {
                Ok(bytes) => bytes,
                Err(_) => return,
            };
            best = best.min(start.elapsed().as_nanos() as u64);
        }
        report(if deflate { "write, DEFLATE" } else { "write, Stored" }, best);
        let mut best = u64::MAX;
        let mut out = Vec::with_capacity(SIZE);
        for _ in 0..RUNS {
            let start = Instant::now();
            let mut archive = match ZipArchive::new(Cursor::new(black_box(bytes.as_slice())), cap) {
                Ok(archive) => archive,
                Err(_) => return,
            };
            for i in 0..MEMBERS {
                out.clear();
                let read = match archive.by_index(i) {
                    Ok(mut file) => file.read_to_end(&mut out),
                    Err(e) => Err(e),
                };
                if read.is_err() || out.len() != SIZE {
                    return;
                }
                black_box(&out);
            }
            best = best.min(start.elapsed().as_nanos() as u64);
        }
        report(if deflate { "read, DEFLATE" } else { "read, Stored" }, best);
        println!("{:<24} {:>8} bytes", "archive", bytes.len());
    }
}
