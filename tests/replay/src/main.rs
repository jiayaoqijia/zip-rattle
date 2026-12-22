// SPDX-License-Identifier: GPL-3.0-only
//! Compare seekable and streaming output from zip 9.10.0.
use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use zip::{Limits, ZipArchive, ZipWriter};

const CAP: Limits = Limits {
    entries: 32,
    member_bytes: 100000,
    total_bytes: 200000,
    metadata_bytes: 100000,
};

struct Input<'a>(&'a [u8]);
impl<'a> Input<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a
    }
    fn num(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }
    fn blob(&mut self) -> &'a [u8] {
        let n = self.num();
        self.take(n as usize)
    }
}
struct Expected<'a> {
    name: &'a str,
    comment: &'a [u8],
    method: u16,
    crc: u32,
    packed: u64,
    header: u64,
    start: u64,
    data: &'a [u8],
}

/// Opening a well-formed archive must not load any nonempty payload.
struct Source<'a> {
    inner: Cursor<&'a [u8]>,
    step: usize,
    blocked: Vec<(u64, u64)>,
    opening: &'a std::cell::Cell<bool>,
}
impl Read for Source<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.step.min(out.len());
        if self.opening.get() {
            let p = self.inner.position();
            assert!(
                !self.blocked.iter().any(|&(a, b)| p < b && p + n as u64 > a),
                "body read at {p}+{n}"
            );
        }
        self.inner.read(&mut out[..n])
    }
}
impl Seek for Source<'_> {
    fn seek(&mut self, at: SeekFrom) -> io::Result<u64> {
        self.inner.seek(at)
    }
}
struct Sink(Vec<u8>, usize);
impl Write for Sink {
    fn write(&mut self, xs: &[u8]) -> io::Result<usize> {
        let n = self.1.min(xs.len());
        self.0.extend_from_slice(&xs[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn compare(
    raw: &[u8],
    comment: &[u8],
    items: &[Expected<'_>],
    step: usize,
    stream: bool,
) -> Vec<u8> {
    let opening = std::cell::Cell::new(true);
    let mut a = ZipArchive::new(
        Source {
            inner: Cursor::new(raw),
            step,
            blocked: items
                .iter()
                .filter(|e| e.packed > 0)
                .map(|e| (e.start, e.start + e.packed))
                .collect(),
            opening: &opening,
        },
        CAP,
    )
    .unwrap();
    opening.set(false);
    assert_eq!(a.len(), items.len());
    assert_eq!(a.is_empty(), items.is_empty());
    assert_eq!(a.comment(), comment);
    assert!(a.by_index(items.len()).is_err());
    assert!(a.by_name("missing").is_err());
    for (i, e) in items.iter().enumerate().rev() {
        let mut f = a.by_index(i).unwrap();
        assert_eq!(f.name(), e.name);
        assert_eq!(f.comment_raw(), e.comment);
        assert_eq!(f.size(), e.data.len() as u64);
        assert_eq!(f.header_start(), e.header);
        assert_eq!(f.data_start(), e.start);
        assert_eq!(f.method(), e.method);
        assert_eq!(f.compressed_size(), e.packed);
        assert_eq!(f.crc32(), e.crc);
        assert_eq!(f.uses_descriptor(), stream && !f.is_dir());
        assert_eq!(f.read(&mut []).unwrap(), 0);
        assert!(!f.verified());
        let mut got = vec![];
        let mut buf = vec![0; step];
        loop {
            let n = f.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            got.extend(&buf[..n]);
            assert!(!f.verified());
        }
        assert!(f.verified());
        assert_eq!(got, e.data);
        drop(f);
        let mut by_name = a.by_name(e.name).unwrap();
        let mut byte = [0; 1];
        let n = by_name.read(&mut byte).unwrap();
        assert_eq!(&byte[..n], &e.data[..n]);
        if i % 2 == 1 {
            by_name.finish().unwrap();
        }
    }
    a.verify_all().unwrap();
    let mut writer = ZipWriter::new_stream(Sink(vec![], step), CAP, comment).unwrap();
    for item in items {
        if item.name.ends_with('/') {
            writer.add_directory(item.name, item.comment).unwrap();
        } else {
            if item.method == 8 {
                writer.start_deflated_file(item.name, item.comment).unwrap();
            } else {
                writer.start_file(item.name, item.comment).unwrap();
            }
            for xs in item.data.chunks(step) {
                writer.write_all(xs).unwrap();
            }
        }
    }
    let bytes = writer.finish().unwrap().0;
    let mut check = ZipArchive::new(Cursor::new(&bytes), CAP).unwrap();
    assert_eq!(check.len(), items.len());
    assert_eq!(check.comment(), comment);
    for item in items {
        let mut f = check.by_name(item.name).unwrap();
        assert_eq!(f.method(), item.method);
        assert_eq!(f.comment_raw(), item.comment);
        assert_eq!(f.uses_descriptor(), !f.is_dir());
        let mut got = vec![];
        f.read_to_end(&mut got).unwrap();
        assert_eq!(got, item.data);
    }
    bytes
}

fn main() {
    let file = std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
    let mut input = Input(&file);
    let mut output = vec![];
    let mut passed = 0;
    let mut dynamic = 0;
    let mut compressed = 0;
    for k in 0..132 {
        let raw = input.blob();
        let comment = input.blob();
        let mut items = vec![];
        for _ in 0..input.num() {
            items.push(Expected {
                name: std::str::from_utf8(input.blob()).unwrap(),
                comment: input.blob(),
                method: input.num() as u16,
                crc: input.num(),
                packed: input.num() as u64,
                header: input.num() as u64,
                start: input.num() as u64,
                data: input.blob(),
            });
        }
        for item in &items {
            if item.method == 8 {
                compressed += 1;
                assert!(item.packed > 0);
                if (raw[item.start as usize] >> 1) & 3 == 2 {
                    dynamic += 1;
                }
            }
        }
        let mut first = None;
        for step in [1, 2, 17, 513, 8192] {
            let result = compare(raw, comment, &items, step, k % 2 == 1);
            output.extend((result.len() as u32).to_le_bytes());
            output.extend_from_slice(&result);
            if let Some(ref saved) = first {
                if k < 66 {
                    assert_eq!(&result, saved);
                }
            } else {
                first = Some(result);
            }
            passed += 1;
        }
    }
    assert!(input.0.is_empty());
    assert_eq!(passed, 660);
    assert_eq!(compressed, 448);
    assert!(dynamic > 0);
    println!("Upstream DEFLATE members {compressed}, first block dynamic {dynamic}");
    limits_and_records();
    rare_layouts();
    write_failures();
    compressed_members();
    std::fs::write(std::env::args().nth(2).unwrap(), output).unwrap();
    println!("ZIP32 replay {passed} passed, 0 failed");
}

fn limits_and_records() {
    for n in [0, 1, 255, 256, 65535, 65536, 0xffffffffu32] {
        let bytes = zip_le::put32(n);
        assert_eq!(bytes, n.to_le_bytes());
        assert_eq!(zip_le::word(&bytes, 0), Some(n));
        assert_eq!(zip_le::word(&bytes, usize::MAX), None);
    }
    let s = b"123456789";
    for i in 0..=s.len() {
        let c = zip_crc::update(zip_crc::begin(), &s[..i]);
        assert_eq!(zip_crc::finish(zip_crc::update(c, &s[i..])), 0xcbf43926);
    }
    let mut budget = zip_budget::Budget::new(3, 7);
    assert!(!budget.charge(3, 8));
    assert!(!budget.charge(4, 7));
    assert_eq!(budget.remaining(), (3, 7));
    assert!(budget.charge(3, 7));
    assert_eq!(budget.remaining(), (0, 0));
    assert_eq!(
        zip_budget::grow(u32::MAX - 2, 1, u64::MAX),
        Some(u32::MAX - 1)
    );
    assert_eq!(zip_budget::grow(u32::MAX - 2, 2, u64::MAX), None);
    assert_eq!(zip_layout::advance(u64::MAX, 1, u64::MAX), None);
    assert_eq!(zip_layout::between(30, 0, 45, true), None);
    assert_eq!(zip_layout::between(30, 1, 30, false), None);
    for crc in [0u32, 0x08074b50, 0xcbf43926, u32::MAX] {
        let d = zip_data::encode(crc, 7, 11);
        let expected: Vec<_> = [0x08074b50, crc, 7, 11]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        assert_eq!(d, expected);
        for record in [&d[..], &d[4..]] {
            assert!(zip_data::descriptor(record, crc, 7, 11));
            for j in 0..record.len() {
                let mut bad = record.to_vec();
                bad[j] ^= 1;
                assert!(!zip_data::descriptor(&bad, crc, 7, 11));
            }
        }
    }
    for tag in [1u16, 0x7075, 0x9901] {
        let [lo, hi] = tag.to_le_bytes();
        assert_eq!(zip_header::extra(&[lo, hi, 0, 0]), None);
    }
    assert_eq!(zip_header::extra(&[3, 0, 1, 0]), None);
    assert!(!zip_data::allowed(1, 0, 3, 3, false));
    assert!(!zip_data::allowed(8, 0, 3, 4, false));
    assert!(!zip_data::allowed(0, 8, 3, 4, false));
    assert!(zip_data::allowed(14, 8, 3, 4, true));
}

fn one() -> Vec<u8> {
    let mut w = ZipWriter::new_stream(Vec::new(), CAP, &[]).unwrap();
    w.start_file("a", &[]).unwrap();
    w.write_all(b"ABC").unwrap();
    w.finish().unwrap()
}
fn rare_layouts() {
    let zip = one();
    // 30 + 1 + 3 + 16 + 46 + 1 + 22
    assert_eq!(zip.len(), 119);
    assert_eq!(zip_le::word(&zip, 34), Some(0x08074b50));
    let exact = Limits {
        entries: 1,
        member_bytes: 3,
        total_bytes: 3,
        metadata_bytes: 2,
    };
    ZipArchive::new(Cursor::new(&zip), exact)
        .unwrap()
        .verify_all()
        .unwrap();
    for cap in [
        Limits {
            entries: 0,
            ..exact
        },
        Limits {
            member_bytes: 2,
            ..exact
        },
        Limits {
            total_bytes: 2,
            ..exact
        },
        Limits {
            metadata_bytes: 1,
            ..exact
        },
    ] {
        assert!(ZipArchive::new(Cursor::new(&zip), cap).is_err());
    }
    let mut no_signature = zip.clone();
    no_signature.drain(34..38);
    no_signature[109..113].copy_from_slice(&46u32.to_le_bytes());
    let mut a = ZipArchive::new(Cursor::new(&no_signature), CAP).unwrap();
    assert!(a.entries()[0].uses_descriptor());
    a.verify_all().unwrap();
    // A CRC numerically equal to a descriptor signature does not make
    // an unsigned descriptor longer. Structure is checked at open. The
    // deliberately wrong checksum must then fail on the content.
    for (mut raw, at, central) in [(zip.clone(), 38, 50), (no_signature, 34, 46)] {
        for p in [at, central + 16] {
            raw[p..p + 4].copy_from_slice(&0x08074b50u32.to_le_bytes());
        }
        let mut archive = ZipArchive::new(Cursor::new(raw), CAP).unwrap();
        assert!(archive.verify_all().is_err());
    }
    let mut wrong = zip.clone();
    wrong[31] ^= 1;
    let mut archive = ZipArchive::new(Cursor::new(wrong), CAP).unwrap();
    let mut item = archive.by_name("a").unwrap();
    item.read_exact(&mut [0; 3]).unwrap();
    assert!(!item.verified());
    assert!(item.read(&mut [0]).is_err());
    assert!(item.read(&mut [0]).is_err());
    for i in 0..zip.len() {
        assert!(
            ZipArchive::new(Cursor::new(&zip[..i]), CAP).is_err(),
            "cut {i}"
        );
    }
    for i in [
        0, 6, 8, 14, 18, 22, 26, 28, 30, 34, 38, 42, 46, 50, 58, 60, 66, 70, 74, 78, 80, 82, 84,
        92, 96, 97, 101, 105, 107, 109, 113, 117,
    ] {
        let mut raw = zip.clone();
        raw[i] ^= 1;
        assert!(
            ZipArchive::new(Cursor::new(raw), CAP).is_err(),
            "changed byte {i}"
        );
    }
    let mut z = ZipWriter::new_stream(Vec::new(), CAP, b"prefix PK\x05\x06 junk").unwrap();
    for c in ["a", "b"] {
        z.start_file(c, &[]).unwrap();
        z.write_all(c.as_bytes()).unwrap();
    }
    let mut raw = z.finish().unwrap();
    raw[96..190].rotate_left(47);
    let mut a = ZipArchive::new(Cursor::new(&raw), CAP).unwrap();
    assert_eq!(a.entries()[0].name(), "b");
    assert_eq!(a.entries()[1].name(), "a");
    a.verify_all().unwrap();
    let mut dup = raw.clone();
    // Rename both instances of b to a. The records stay disjoint.
    dup[48 + 30] = b'a';
    dup[96 + 46] = b'a';
    assert!(ZipArchive::new(Cursor::new(dup), CAP).is_err());
    raw[96 + 42..96 + 46].copy_from_slice(&0u32.to_le_bytes());
    assert!(ZipArchive::new(Cursor::new(raw), CAP).is_err());
    // A structurally plausible alternate end, embedded in an empty
    // archive's comment, would be preferred over the actual end record.
    let comment = zip_emit::end(0, 0, 22, 0);
    let w = ZipWriter::new_stream(Vec::new(), CAP, &comment).unwrap();
    assert!(w.finish().is_err());
}

#[derive(Default)]
struct Fault {
    bytes: Vec<u8>,
    calls: usize,
}
impl Write for Fault {
    fn write(&mut self, xs: &[u8]) -> io::Result<usize> {
        self.calls += 1;
        let n = match self.calls {
            1 => xs.len(),
            2 => return Err(io::ErrorKind::Interrupted.into()),
            3 => xs.len().min(2),
            _ => return Err(io::Error::other("stopped")),
        };
        self.bytes.extend_from_slice(&xs[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn write_failures() {
    let mut sink = Fault::default();
    let mut w = ZipWriter::new_stream(&mut sink, CAP, &[]).unwrap();
    w.start_file("a", &[]).unwrap();
    assert_eq!(
        w.write(b"ABC").unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
    assert_eq!(w.write(b"ABC").unwrap(), 2);
    assert!(w.write(b"C").is_err());
    assert!(w.finish().is_err());
    assert_eq!(sink.calls, 4);
    assert_eq!(&sink.bytes[31..], b"AB");
    let cap = Limits {
        entries: 2,
        member_bytes: 3,
        total_bytes: 3,
        metadata_bytes: 4,
    };
    let mut w = ZipWriter::new_stream(Sink(vec![], 2), cap, &[]).unwrap();
    assert!(w.write(b"one").is_err());
    assert!(w.start_file("", &[]).is_err());
    assert!(w.start_file("a/", &[]).is_err());
    assert!(w.start_file("a", &[255]).is_err());
    assert!(w.add_directory("a", &[]).is_err());
    w.start_file("a", &[]).unwrap();
    assert!(w.write(b"four").is_err());
    assert_eq!(w.write(b"ABC").unwrap(), 2);
    w.write_all(b"C").unwrap();
    assert!(w.start_file("a", &[]).is_err());
    assert!(w.start_file("bb", &[]).is_err());
    w.start_file("b", &[]).unwrap();
    assert!(w.write(b"D").is_err());
    w.finish_file().unwrap();
    w.finish_file().unwrap();
    let wire = w.finish().unwrap().0;
    let mut a = ZipArchive::new(Cursor::new(wire), cap).unwrap();
    assert_eq!(a.entries()[0].size(), 3);
    assert_eq!(a.entries()[1].size(), 0);
    a.verify_all().unwrap();
}

fn framed(payload: &[u8], size: u32, crc: u32) -> Vec<u8> {
    let packed = payload.len() as u32;
    let mut wire = zip_emit::local(8, 8, 1);
    wire.push(b'a');
    wire.extend(payload);
    wire.extend(zip_data::encode(crc, packed, size));
    let at = wire.len() as u32;
    wire.extend(zip_emit::central(8, 8, crc, packed, size, 1, 0, false, 0));
    wire.push(b'a');
    wire.extend(zip_emit::end(1, 47, at, 0));
    wire
}

fn compressed_members() {
    assert_eq!(zip_data::progress(4, 5, 2, 0, false), Some((2, 5)));
    assert_eq!(zip_data::progress(4, 5, 0, 2, false), Some((4, 3)));
    assert_eq!(zip_data::progress(4, 5, 0, 0, false), None);
    assert_eq!(zip_data::progress(4, 5, 3, 5, true), None);
    assert_eq!(zip_data::progress(4, 5, 4, 4, true), None);
    assert_eq!(zip_data::progress(4, 5, 4, 5, true), Some((0, 0)));
    assert_eq!(zip_data::progress(0, 0, 0, 0, true), Some((0, 0)));
    assert_eq!(zip_data::progress(4, 5, usize::MAX, 2, false), None);
    assert_eq!(zip_data::progress(4, 5, 2, usize::MAX, false), None);
    let exact = Limits {
        member_bytes: 0,
        total_bytes: 0,
        ..CAP
    };
    ZipArchive::new(Cursor::new(framed(&[3, 0], 0, 0)), exact)
        .unwrap()
        .verify_all()
        .unwrap();
    let mut bad = ZipArchive::new(Cursor::new(framed(&[3, 0], 0, 1)), exact).unwrap();
    let mut f = bad.by_index(0).unwrap();
    assert_eq!(f.read(&mut []).unwrap(), 0);
    assert!(f.read(&mut [0; 1]).is_err());
    assert!(!f.verified());
    assert!(f.finish().is_err());

    // A valid final stored DEFLATE block yielding one byte.
    let raw = [1, 1, 0, 254, 255, b'A'];
    let crc = 0xd3d99e8b;
    ZipArchive::new(Cursor::new(framed(&raw, 1, crc)), CAP)
        .unwrap()
        .verify_all()
        .unwrap();
    let mut trailing = raw.to_vec();
    trailing.push(0);
    for wire in [
        framed(&raw, 2, crc),
        framed(&raw, 0, crc),
        framed(&raw, 1, crc ^ 1),
        framed(&trailing, 1, crc),
        framed(&[3, 0, 3, 0], 0, 0),
        framed(&[7], 0, 0),
        framed(&[], 0, 0),
    ] {
        let mut archive = ZipArchive::new(Cursor::new(wire), CAP).unwrap();
        assert!(archive.verify_all().is_err());
    }
    for cut in 0..raw.len() {
        let mut a = ZipArchive::new(Cursor::new(framed(&raw[..cut], 1, crc)), CAP).unwrap();
        assert!(a.verify_all().is_err());
    }

    let mut seed = 4321u32;
    let input: Vec<_> = (0..40000)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        })
        .collect();
    let mut z = ZipWriter::new_stream(Sink(vec![], 3), CAP, b"").unwrap();
    z.start_deflated_file("a", b"").unwrap();
    let n = z.write(&input).unwrap();
    assert!(n > 0 && n < input.len());
    z.write_all(&input[n..]).unwrap();
    z.flush().unwrap();
    z.flush().unwrap();
    z.write_all(b"tail").unwrap();
    z.flush().unwrap();
    z.flush().unwrap();
    z.start_deflated_file("b", b"").unwrap();
    z.flush().unwrap();
    z.flush().unwrap();
    z.start_file("c", b"").unwrap();
    z.write_all(b"after").unwrap();
    let bytes = z.finish().unwrap().0;
    let mut a = ZipArchive::new(Cursor::new(&bytes), CAP).unwrap();
    assert!(a.entries()[0].compressed_size() > 8192);
    let mut sample = vec![];
    a.by_index(0).unwrap().read_to_end(&mut sample).unwrap();
    assert_eq!(sample, [&input[..], b"tail"].concat());
    assert_eq!(a.entries()[1].size(), 0);
    assert_eq!(a.entries()[1].method(), 8);
    assert_eq!(a.entries()[2].method(), 0);
    a.verify_all().unwrap();

    // Failure to drain a previously accepted chunk must happen before
    // new bytes are accepted. Any partial wire output is discarded.
    let mut sink = Fault::default();
    let mut w = ZipWriter::new_stream(&mut sink, CAP, b"").unwrap();
    w.start_deflated_file("a", b"").unwrap();
    assert!(w.write(&input).unwrap() > 0);
    assert!(w.write(b"bad").is_err());
    assert!(w.finish().is_err());
    assert_eq!(sink.calls, 4);
}
