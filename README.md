<p align="center">
  <img src="docs/logo.svg" width="112" alt="" />
</p>

<h1 align="center">zip-rattle</h1>

<p align="center">
  <strong>ZIP32 archives, Stored and DEFLATE, with the format's records and checksum proved</strong>
  <br />
  Part of the Rust crate <a href="https://github.com/zip-rs/zip2"><code>zip</code></a>, rewritten in <a href="https://github.com/anthropics/rattle">Rattle</a>
</p>

<p align="center">
  <a href="#formal-verification"><img src="https://img.shields.io/badge/proofs-machine--checked-brightgreen" alt="proofs: machine-checked" /></a>
  <img src="https://img.shields.io/badge/unsafe-none-brightgreen" alt="unsafe: none" />
  <img src="https://img.shields.io/badge/axioms-none-brightgreen" alt="axioms: none" />
  <a href="#tests"><img src="https://img.shields.io/badge/tested%20against%20zip%209.10.0-660%20replays%20both%20ways-blue" alt="tested against zip 9.10.0: 660 replays both ways" /></a>
  <a href="#security"><img src="https://img.shields.io/badge/status-research%2C%20unaudited-orange" alt="status: research, unaudited" /></a>
</p>

<p align="center">
  <a href="https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56"><img src="https://img.shields.io/badge/Rattle-3237c1496-blue?logo=anthropic&amp;logoColor=white" alt="Rattle: 3237c1496" /></a>
  <a href="https://github.com/zip-rs/zip2"><img src="https://img.shields.io/badge/port%20of-zip-dea584?logo=rust&amp;logoColor=white" alt="port of: zip" /></a>
  <img src="https://img.shields.io/badge/platform-x86--64%20Linux-555555?logo=linux&amp;logoColor=white" alt="platform: x86-64 Linux" />
  <a href="#use-it-with-an-ai-model"><img src="https://img.shields.io/badge/AI%20skill-included-d97757?logo=claude&amp;logoColor=white" alt="AI skill: included" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-a42e2b?logo=gnu&amp;logoColor=white" alt="license: GPL-3.0" /></a>
</p>

<p align="center">
  <a href="#quickstart">Quickstart</a> &middot;
  <a href="#formal-verification">Formal verification</a> &middot;
  <a href="#what-it-took">What it took</a> &middot;
  <a href="#design">Design</a> &middot;
  <a href="#api">API</a> &middot;
  <a href="#tests">Tests</a> &middot;
  <a href="#benchmarks">Benchmarks</a> &middot;
  <a href="#use-it-with-an-ai-model">AI skill</a> &middot;
  <a href="#faq">FAQ</a>
</p>

---

> [!WARNING]
> **This is a research project, and it isn't ready for production.** Rattle is itself a research preview, and
> nobody has audited this code for security. The interface may change without notice. Use it on inputs that you trust,
> and read [SECURITY.md](SECURITY.md) first.

> [!IMPORTANT]
> **Tested, but not proved:** the archive code in `zip` itself: how the reader walks the directory and the extents, how
> it drives DEFLATE and charges the budgets, and what the writer emits in which order. It is Rust in Rattle's dialect,
> so it is proved free of undefined behaviour, and the tests compare it with the crate `zip` 9.10.0 in both directions.
> **Proved:** what it calls, in eight libraries: little-endian fields, the fixed parts of the three records, extents
> and the end record, flags and data descriptors, codec progress, the budgets, and the CRC-32, which is the code of
> [crc32fast-rattle](https://github.com/jiayaoqijia/crc32fast-rattle/tree/4712b4990c027b1213c249c1908061274d2d80c1)
> with a proof that it gives the checksum of PKWARE's definition. DEFLATE comes from
> [miniz_oxide-rattle](https://github.com/jiayaoqijia/miniz_oxide-rattle/tree/868144478e1e6e6c66d43946e396bb12c7f7e350),
> whose own stream loop is tested in the same way.
> **Missing:** ZIP64, extraction to disk, encryption, other compression methods and spanned archives. The
> [whole list](#what-is-missing) is below.

A ZIP archive is a sequence of members, each with a local header and its data, followed by a central directory that
lists them again and an end record that points at the directory. Readers trust those offsets and sizes, so a field read
at the wrong place, an extent that overlaps another or a checksum that is computed wrong gives wrong data, or in C a
read out of bounds. Here the arithmetic of those records has contracts that are proved, and the code that uses them is
proved never to read or write out of bounds.

```rust
use std::io::{Cursor, Read, Write};
use zip::{Limits, ZipArchive, ZipWriter};

fn main() -> std::io::Result<()> {
    let cap = Limits { entries: 2, member_bytes: 1024, total_bytes: 1500, metadata_bytes: 256 };
    let mut writer = ZipWriter::new_stream(Vec::new(), cap, b"sample")?;
    writer.start_file("first", b"")?;
    writer.write_all(b"skip")?;
    writer.start_file("last", b"")?;
    writer.write_all(b"partial")?;
    let bytes = writer.finish()?;

    let mut archive = ZipArchive::new(Cursor::new(bytes), cap)?;
    let mut last = archive.by_name("last")?;
    let mut prefix = [0; 4];
    last.read_exact(&mut prefix)?;
    assert!(!last.verified());
    last.finish()?; // drains the member and checks its CRC
    assert_eq!(prefix, *b"part");
    archive.by_index(0)?.finish()?;
    Ok(())
}
```

That is a shorter form of [`example/src/main.rs`](example/src/main.rs), which every build compiles and the quickstart
runs.

| Claim | Status |
|:--|:--|
| Little-endian fields are read at any offset and written exactly, and a read that succeeds had the bytes and fits its type | **Proved** (`zip_le`) |
| The fixed parts of the local, central and end records are parsed and emitted exactly | **Proved** (`zip_header`, `zip_emit`) |
| Extents are added without overflow and stay below the limit, and the gap to the next record is exact | **Proved** (`zip_layout`) |
| Flags and method agree, the local header agrees with the directory, and a data descriptor is 12 or 16 exact bytes | **Proved** (`zip_data`) |
| A codec step never overspends either extent, a nonfinal one makes progress, and the end leaves nothing of either | **Proved** (`zip_data::progress`) |
| The CRC-32 is PKWARE's, and the checksum of a chunk resumes on any suffix | **Proved** (`zip_crc`, with crc32fast-rattle's code) |
| A rejected charge to the budgets changes nothing, and an accepted one conserves both amounts | **Proved** (`zip_budget`) |
| No program built here has undefined behaviour, whatever bytes it reads | **Proved** |
| The reader gives the members that `zip` 9.10.0 wrote, and `zip` reads back what this writer writes | **Tested**: 132 archives, 660 replays, both ways |
| DEFLATE decodes and encodes correctly | **Tested** here, with 448 members from upstream. The codec is miniz_oxide-rattle's |
| Speed | **Measured**: Stored is about seven times slower than Rust, and DEFLATE reads about nine times slower, see [Benchmarks](#benchmarks) |
| Every archive that another reader accepts is accepted here | **No claim**: the reader is [strict](#how-it-differs) |

## Features

- **Read** a ZIP32 archive over `Read + Seek`: the central directory, then any member by name or by index, a piece at
  a time, with the CRC checked at its end.
- **Write** a new archive to a forward-only `Write`, with Stored or DEFLATE members, directories and comments, and
  signed data descriptors.
- **Limits** on entries, member bytes, total bytes and metadata bytes, charged before the work is done.
- **Strict extents.** Records must abut, from offset zero to the end comment, with no overlaps, gaps or prefixes.
- No `unsafe`, no axioms.

## Quickstart

You need x86-64 Linux with AVX2, gcc, Python 3, Git, Rust with Cargo, and
[Bazelisk](https://bazel.build/install/bazelisk), installed as `bazel`. Rattle has no package manager and no binary
release, so build its compiler from source first. That takes four to six hours, needs [rustup](https://rustup.rs) and
32 GiB of memory, and has to be done once. Rattle's
[README](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md#building-from-source)
says more.

```
# Rattle, at the commit that this repository is proved with
git clone https://github.com/anthropics/rattle.git
git -C rattle checkout 3237c1496
(cd rattle/antt && rustup target add x86_64-unknown-linux-musl)
(cd rattle/rattle && ./bootstrap.sh)
```

Then get this repository beside it, check every proof, and run the tests. Bazel fetches miniz_oxide-rattle at a fixed
commit, and Cargo fetches the crates of the comparison, at the versions of its lock file:

```bash
git clone https://github.com/jiayaoqijia/zip-rattle.git
cd zip-rattle
bazel build //...
bazel-bin/example/example

# Write the test archives with the Rust crate, read and write them again here, and read those with the Rust crate
mkdir -p build
cargo run --locked --release --manifest-path tests/oracle/Cargo.toml >build/input
bazel-bin/tests/replay/replay build/input build/output
cargo run --locked --release --manifest-path tests/oracle/Cargo.toml -- check <build/output
```

The first build also checks the proofs of Rattle's standard library, which takes about a quarter of an hour on 32
cores. This repository's own proofs, with those of miniz_oxide-rattle, take a few minutes more.

### In your own project

Add this to your `MODULE.bazel`, with the real paths:

```starlark
bazel_dep(name = "rattle")
local_path_override(module_name = "rattle", path = "../rattle/rattle")

bazel_dep(name = "zip_rattle")
local_path_override(module_name = "zip_rattle", path = "../zip-rattle")
```

Then put `"@zip_rattle//zip"` in a target's `deps`, beside `"@rattle//library/std"`. The pin of miniz_oxide-rattle is a
repository rule, so it holds in your module too and needs nothing more.

## Formal verification

`bazel build` checks the proof of every contract, and makes no executable if one fails. The proved libraries rest on
definitions in their `specs` folders, which are plain arithmetic on natural numbers and lists. This is the checksum,
from [`zip_crc/specs/Lib.antt`](zip_crc/specs/Lib.antt), one bit at a time as PKWARE's APPNOTE describes it:

```
bit c = cond (eqb (c % 2) 0) (c / 2) (bit_xor (c / 2) 0xedb88320)   -- one step of the reflected register
nibble c = bit (bit (bit (bit c)))
byte c b = nibble (nibble (bit_xor c b))                          -- eight steps per byte

fold c [] = c
fold c (x ∷ xs) = fold (byte c x) xs
```

The code reads 16 bytes at a time with tables, which is crc32fast-rattle's. Its contracts are in terms of its own
definition, and [`zip_crc/proofs/Lib.antt`](zip_crc/proofs/Lib.antt) proves that the two give the same register for
every list of bytes.

```mermaid
flowchart LR
    src["<b>zip_*/src</b><br/>code with contracts"] --> rattle["<b>rattle</b><br/>the compiler"]
    specs["<b>zip_*/specs</b><br/>APPNOTE arithmetic"] --> rattle
    archive["<b>zip/src</b><br/>archive code, Rust dialect"] --> rattle
    rattle --> goals["proof goals"]
    goals --> antt{"<b>AnTT</b><br/>the proof checker"}
    proofs["<b>zip_*/proofs</b><br/>answers to the goals"] --> antt
    antt -- "each goal is proved" --> exe["x86-64 executable"]
    antt -- "a goal is open" --> stop["no executable"]
    classDef good fill:#d3f9d8,stroke:#2b8a3e,color:#1b1b1b
    classDef bad fill:#ffe3e3,stroke:#c92a2a,color:#1b1b1b
    class exe good
    class stop bad
```

### What is proved

| Library | Function | Contract |
|:--|:--|:--|
| [`zip_le`](zip_le/src/lib.rt) | `half(xs, p)`, `word(xs, p)` | The 16- or 32-bit little-endian value at `p`, or `None`. A value means the bytes were there, and it fits |
| | `put16(n)`, `put32(n)` | The exact bytes |
| [`zip_header`](zip_header/src/lib.rt) | `fields(h, central)`, `central(h)`, `local(h, name)` | Signature, fixed offsets and lengths of the 30- and 46-byte headers, a local origin, a single disk |
| | `extra(xs)` | One extra field's ID and length, advancing by at least four bytes and staying inside |
| [`zip_emit`](zip_emit/src/lib.rt) | `local`, `central`, `end`, `fields` | The exact bytes of each fixed record, of 30, 46, 22 and 26 bytes |
| [`zip_layout`](zip_layout/src/lib.rt) | `advance(start, len, limit)` | `Some (start + len)` exactly when it is at most `limit` and below 2^32 − 1 |
| | `end(xs, at, cap)` | A plausible end record: a count of at most `cap`, and a directory that fits before it |
| | `between(body, packed, next, descriptor)` | The end of the data and the exact gap to the next record, at most 16 bytes |
| [`zip_data`](zip_data/src/lib.rt) | `allowed`, `local` | Flags and method allowed, Stored sizes equal, and the local header agrees with the directory |
| | `descriptor(xs, crc, packed, size)`, `encode(…)` | A 12- or 16-byte descriptor that matches, and the signed 16-byte form |
| | `progress(packed, plain, used, made, terminal)` | Both remainders shrink by exactly what was used and made, a nonfinal step makes progress, and the end leaves 0 and 0 |
| [`zip_crc`](zip_crc/src/lib.rt) | `begin()`, `update(c, xs)`, `finish(c)` | All ones, `fold c xs`, and the complement. `update` on a chunk resumes on any suffix |
| [`zip_budget`](zip_budget/src/lib.rt) | `grow(used, n, cap)` | `Some (used + n)` exactly when it is at most `cap` and below 2^32 − 1 |
| | `Budget::charge(bytes, headers)` | Both counters drop by exactly the amounts, or neither changes |
| [`crc32fast`](crc32fast/src/lib.rt) | `Hasher::update`, `hash`, `combine` | crc32fast-rattle's contracts, against its own bit-at-a-time definition |

Every program that Bazel builds here, which are the example, the test and the benchmark, is proved to have no undefined
behaviour, with `zip` and miniz_oxide-rattle below it: no read or write out of bounds, and no use of freed or
uninitialised memory. [SOUNDNESS.md](SOUNDNESS.md) says exactly what that covers.

### What is only tested

`zip/src` is Rust in Rattle's dialect, with no contracts. A panic there aborts the program, and none happened in any
test. Whether it passes the right offsets to the proved functions, calls the checksum and the budgets at the right
times, walks the directory in the right order and drives DEFLATE correctly is tested only. So is the agreement with
`zip` 9.10.0.

### What the proofs rest on

- **The definitions** in each library's `specs`, and PKWARE's APPNOTE, sections 4.3 and 4.4, as they read it.
- **The contracts.** A proof shows that the code does what they say, not that they say what you want.
- **AnTT**, which checks the proofs, **Rattle's front end** and its Rust dialect, which turn the source into the form
  that the proofs are about, the **machine model** of x86-64 and Linux, and **the build**: Rattle's executable, Bazel
  and its caches. [SOUNDNESS.md](SOUNDNESS.md) has the details.

## What it took

Lines, without comments and blank ones:

| Part | Code | Contracts and specification | Proofs |
|:--|--:|--:|--:|
| `zip_le` | 27 | 16 | 5 |
| `zip_header` | 42 | 28 | 5 |
| `zip_emit` | 54 | 19 | 5 |
| `zip_layout` | 37 | 25 | 5 |
| `zip_data` | 53 | 25 | 5 |
| `zip_crc` | 27 | 17 | 34 |
| `zip_budget` | 40 | 11 | 5 |
| `zip`, in Rust's dialect | 695 | | |

Most goals close with the default tactic. `zip_crc` needed three short lemmas to meet crc32fast-rattle: that one step
of the two registers is the same, by cases on the low bit, that eight steps make one byte, and, by induction over the
list, that the two folds agree. crc32fast-rattle's own 589 lines of code are copied in `crc32fast/` with their proofs.

## Design

```mermaid
flowchart LR
    A[Seek to end] --> B[Read central directory]
    B --> C[Check physical extents and descriptors]
    C --> D[Select by name or index]
    D --> E[Read payload in chunks]
    E --> F[Verify CRC at EOF]
```

Opening a well-formed supported archive reads the directory, local metadata and data descriptors without requesting
member contents. A seek source may buffer more data internally. The backward search can perform 65,535 single-byte
reads for a maximal archive comment. The last plausible end record wins. Failure to validate that directory aborts the
open.

Method 8 uses raw DEFLATE from miniz_oxide-rattle. Decoding accepts stored, fixed and dynamic blocks. The decoder is
limited to the declared output size and the source to the exact compressed extent. Early end, trailing compressed
bytes, a wrong logical length and stalled codec calls are refused. Read with room for output even for an empty member,
so the decoder can check the final block and the CRC.

The encoder uses fixed codes and bounded lookahead. Different input chunks can give different compressed sizes. A short
write can consume only a prefix of the input. The writer holds up to 8192 encoded bytes between calls in addition to
the codec state. A later write, `flush` or `finish` can surface sink errors. `flush` sends a sync marker without ending
the member.

```mermaid
flowchart LR
    A[Logical bytes] --> B[Budget and CRC]
    B --> C[Fixed codes]
    C --> D[Pending output]
    D --> E[Sink]
    E --> F[Packed extent]
    F --> G[Descriptor]
    B --> G
```

## API

| Item | What it does |
|:--|:--|
| `ZipArchive::new(reader, limits)` | Reads the directory and checks every extent and descriptor |
| `len()`, `entries()`, `comment()`, `into_inner()` | The members in directory order, the archive comment, and the source |
| `by_index(i)`, `by_name(name)` | A `ZipFile` that reads one member. Names are compared exactly |
| `ZipFile::read`, `verified()`, `finish()` | Bytes of the member, whether its CRC has been checked, and draining with the check |
| `verify_all()` | Drains and checks each member |
| `Entry` | `name`, `comment_raw`, `crc32`, `method`, `compressed_size`, `size`, `header_start`, `data_start`, `is_dir`, `uses_descriptor` |
| `ZipWriter::new_stream(sink, limits, comment)` | Starts an archive at logical position zero |
| `start_file`, `start_deflated_file`, `add_directory` | A Stored member, a DEFLATE member, or an empty directory with a trailing slash |
| `write_all`, `finish_file`, `finish()` | Content, the end of a member, and the directory and end record. Flush the returned sink |
| `Limits { entries, member_bytes, total_bytes, metadata_bytes }` | Caps over the whole archive |

Treat bytes as provisional until a read with room for data reaches the end, or `finish` succeeds: only then is the CRC
checked. Dropping a `ZipFile` can leave its data unchecked. Starting another member closes the previous one. Files get
signed 16-byte descriptors. On failure, discard the incomplete output.

### Format and limits

| Input | Policy |
|---|---|
| Extents | One disk, from offset zero through the end comment, under 4,294,967,295 bytes. Records must abut, with no prefixes, overlaps, gaps, suffixes or ZIP64 sentinels. At most 65,534 entries. |
| Names | Unique nonempty UTF-8 labels, ASCII when bit 11 is clear. No NUL or final backslash. A final slash marks an empty Stored directory. Labels have no path semantics. |
| Metadata | Archive comments are bytes. Entry comments are UTF-8 when bit 11 is set. Extra field framing is checked, IDs 0x0001, 0x7075 and 0x9901 are refused and other fields are skipped. Permissions, versions, timestamps and external attributes are ignored. |
| Data | Equal packed and plain sizes for Stored. Exactly one raw stream for DEFLATE. With bit 3 set, zero fields in the local header and an exact 12- or 16-byte descriptor. The width comes from the offsets, even when the CRC equals the optional signature. |
| Limits | `entries`, `member_bytes`, `total_bytes` and `metadata_bytes`. The two data budgets apply to uncompressed sizes. Metadata includes the archive comment and the variable name, extra and comment bytes on the wire, counting local and central copies. These limits do not bound process memory or repeated reads. |

### What is missing

- ZIP64, spanned and split archives, and archives with a prefix such as a self-extracting stub.
- Encryption, and every compression method but Stored and DEFLATE.
- Extraction to disk: names are labels, and nothing here turns them into paths.
- Appending to an archive, or writing to a seekable sink without descriptors.
- Proofs of the archive code in `zip/src`.

### How it differs

The API is its own, close to that of `zip` 9.10.0 but not the same: every reader and writer takes `Limits`, there is no
`FileOptions`, and there are no timestamps or permissions. The reader is stricter: records must abut, the last
plausible end record wins, and trailing compressed bytes inside a member's extent are refused. The writer always uses
data descriptors and fixed Huffman codes, so its DEFLATE archives are larger.

## Use it with an AI model

[`skills/zip-rattle`](skills/zip-rattle/SKILL.md) is a skill for Claude Code and other tools that read
[Agent Skills](https://agentskills.io). It tells the model how to add the library to a project, what each function
promises, and what a proof can build on. In Claude Code:

```
/plugin marketplace add jiayaoqijia/zip-rattle
/plugin install zip-rattle@zip-rattle
```

Or copy the folder into your tool's folder of skills:

```bash
cp -r skills/zip-rattle ~/.claude/skills/
```

Then ask for what you need, for example:

> Pack these log files into a ZIP archive with DEFLATE, then read it back and check every member.

Rattle's own [two skills](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/skills)
help with the language and its proofs, so install them too.

## Layout

```
zip/                the archive reader and writer, in Rust's dialect
zip_le/             little-endian fields: src, specs, proofs
zip_header/         the fixed parts of the local and central headers, and extra fields
zip_emit/           the bytes of the fixed records
zip_layout/         extents, the end record and the gaps between records
zip_data/           flags, data descriptors and codec progress
zip_crc/            the CRC-32, and its proof against crc32fast
zip_budget/         the budgets
crc32fast/          crc32fast-rattle's CRC-32, copied with its proofs
example/            the program above
tests/oracle/       writes and checks the test archives with zip 9.10.0
tests/replay/       reads them here and writes them again
bench/              the benchmark, and bench/rust for the crate
evidence/           the planted bugs
```

## Tests

The locked `zip` 9.10.0 oracle uses flate2 with zlib-rs. It writes 33 cases twice, once with a seekable sink and once
as a stream, for each of the Stored-only and mixed profiles. The linked replay reads the 132 archives with five
transfer limits (1, 2, 17, 513 and 8192 bytes) and writes them again. A test reader traps if indexing asks for any byte
of a valid member body. The oracle then reads all the rebuilt archives with `zip` and compares directory order, names,
comments, methods, checksums and content. Only the forward check compares physical offsets and packed sizes. On Linux,
from a fresh clone:

```
Both entries verified.
Upstream DEFLATE members 448, first block dynamic 4
ZIP32 replay 660 passed, 0 failed
upstream ZIP readback 660 passed, 0 failed
```

Further tests cover signed and unsigned descriptors, reordered records, a CRC failure after zero bytes, truncation,
extra compressed data, interrupted and failing sinks, repeated flushes and budget boundaries. The tests hold their
generated fixtures in memory.

### Planted bugs

A contract that is too weak can still be proved. So bugs were planted in the proved libraries, one at a time, and the
build had to refuse each with a goal of the contract left open. 25 count. 18 were planted before the checksum moved to
crc32fast-rattle's code, in every library, and 11 of them in an independent review. 7 more were planted in `zip_crc`
after the move, in `update`, `bit`, `nibble`, `byte` and `begin`, and the old one in `finish` was planted again. One
more, in crc32fast's own loop, was refused only inside one of crc32fast's proofs, so it isn't counted. A harmless twin,
which names the result of `finalize` before flipping it, was accepted.
[`evidence/controls.tsv`](evidence/controls.tsv) lists each change and the goal that stayed open. After each, the
originals were restored and built again with exit status 0.

## Benchmarks

Time per MiB of plain data for an archive of 16 members of 64 KiB of text-like data, and the lower the better. `Rust` is
zip 9.10.0 with flate2 and zlib-rs at the default level, compiled by rustc 1.97 with LTO. Rattle always assumes AVX2,
and the last column lets rustc assume it too.

| Operation | This crate | Rust | Rust with AVX2 |
|:--|--:|--:|--:|
| Write, Stored | 0.96 ms | **0.14 ms** | 0.15 ms |
| Read, Stored | 0.93 ms | **0.11 ms** | 0.12 ms |
| Write, DEFLATE | 50.0 ms | 61.8 ms | 74.7 ms |
| Read, DEFLATE | 44.6 ms | 5.28 ms | **4.77 ms** |
| Archive with DEFLATE | 651,356 bytes | **339,287 bytes** | 339,287 bytes |

Best of 15 runs, three times, on a shared cloud machine (Intel Xeon at 2.2 GHz) with a load of 40 to 60 from other
builds on 32 cores, so the DEFLATE rows varied by up to half between runs and small differences mean little. Stored
members spend most of their time in the CRC. With crc32fast-rattle's code, which reads 16 bytes at a time with
tables, they are about ten times faster than with the bit-at-a-time loop that this repository had before, and about
seven times slower than Rust, whose crc32fast can use the processor's carry-less multiplication. The encoder uses only fixed
Huffman codes, so its archives are larger, and it writes about as fast as zlib-rs at its default level. Reading DEFLATE is about nine times
slower than zlib-rs. `bazel-bin/bench/bench` and `cargo run --release` in `bench/rust` run the two programs.

## FAQ

### Is the whole reader proved?

No. The arithmetic of the records, the checksum, the budgets and the check of each codec step are proved, and the rest
is proved free of undefined behaviour and tested. An archive that makes the reader return wrong data without breaking
memory safety is possible in principle, and only the tests and the CRC speak against it.

### Can it unpack an archive into a folder?

No. Names are labels, and there is no extraction to disk. That keeps path traversal out of this library: if you write
members to files, check the names yourself.

### Is it ready for production?

No. See the warning at the top, and [SECURITY.md](SECURITY.md).

### Can I use it from Rust or C?

Not directly. Rattle builds Rattle programs, and `zip/src` is Rust only in Rattle's dialect. A Rust program can keep
using `zip`.

### Why is there no CI badge?

Checking the proofs needs a large Linux machine, so there is no CI. The quickstart is what a reviewer runs.

## Security

Please report security problems privately, as [SECURITY.md](SECURITY.md) says, and not in a public issue.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License and credits

GPL-3.0-only, see [LICENSE](LICENSE). The crate `zip` is by Mathijs van de Nes, Marli Frost, Ryan Levick, Chris Hennick
and contributors, under MIT. [THIRD_PARTY.md](THIRD_PARTY.md) lists what this port uses from elsewhere: PKWARE's
APPNOTE, crc32fast-rattle and the crate crc32fast that it follows, and miniz_oxide-rattle. Rattle is by Anthropic.
