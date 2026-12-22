<img src="docs/logo.svg" width="90" alt="ZIP record pointer">

# zip-rattle

**Private checkpoint, ZIP32 Stored and DEFLATE.** Open an archive over `Read + Seek`, select members by name or index and read one piece at a time. Write new archives to a forward-only `Write` sink. This partial port of [zip 9.10.0](https://crates.io/crates/zip/9.10.0) requires explicit resource budgets. The interface differs from upstream.

**No ZIP64, other compression methods, encryption, extraction or spanning.** Seven Rattle libraries specify record operations, checksum, codec progress and budget updates. The Rust archive API and its I/O sequencing have tests only. Research preview, unaudited. Use controlled inputs and review [security limits](SECURITY.md) first.

## Quickstart

Use x86-64 Linux, Bazel 9.3.1, Rust 1.97 and a built [Rattle checkout](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56) next to this repository. Bazel fetches the public [miniz_oxide-rattle](https://github.com/jiayaoqijia/miniz_oxide-rattle/tree/868144478e1e6e6c66d43946e396bb12c7f7e350) at that commit for DEFLATE, and Cargo fetches the comparison's crates at the versions of its lock file. In the repository root run

```bash
set -eu
bazel build //...
bazel-bin/example/example
mkdir -p build
cargo run --locked --release --manifest-path tests/oracle/Cargo.toml > build/input
bazel-bin/tests/replay/replay build/input build/output
cargo run --locked --release --manifest-path tests/oracle/Cargo.toml -- check < build/output
```

The [example](example/src/main.rs) writes two records, seeks to the second by name, reads only its prefix and drains the rest to check the checksum. It then checks the first member by index. Link the public target `//zip:zip` in a Rattle binary with a Rust entry point. An external consumer adds `zip_rattle` to its own `MODULE.bazel` with `bazel_dep` and an override that names this checkout, beside `rattle`. The pin of miniz_oxide-rattle is a repository rule, so it holds there too and needs nothing more.

## Reading and writing

```mermaid
flowchart LR
    A[Seek to end] --> B[Read central directory]
    B --> C[Check physical extents and descriptors]
    C --> D[Select by name or index]
    D --> E[Read payload in chunks]
    E --> F[Verify CRC at EOF]
```

Opening a well-formed supported archive reads the directory, local metadata and data descriptors without requesting member contents. A seek source may buffer more data internally. The backward search can perform 65,535 single-byte reads for a maximal archive comment. The last plausible end record wins. Failure to validate that directory aborts the open.

* `ZipArchive::new(reader, limits)` builds an index. `entries()` follows directory order even if the records appear in another order on disk.
* `Entry::method()` reports 0 or 8. `compressed_size()` reports the size on disk excluding the descriptor. `size()` reports the uncompressed size.
* `by_index` and `by_name` borrow the archive exclusively. Treat bytes as provisional through the last successful payload read. A further read with room for data checks CRC at EOF. `ZipFile::finish` drains and checks the member. Dropping it can leave data unchecked. `verify_all` drains each entry.
* `ZipWriter::new_stream(sink, limits, archive_comment)` starts at logical position zero. Use `start_file(name, comment)` for Stored or `start_deflated_file(name, comment)` for DEFLATE. Stream content with `write_all`. Use `add_directory` with a trailing slash. Starting another member closes the previous one. Files get signed 16-byte descriptors. Directory entries are empty.
* Call `finish()` and flush the returned sink. Finish refuses a later plausible end record inside the footer and comment. Discard incomplete output on failure.

## DEFLATE streams

Method 8 uses raw DEFLATE from `miniz_oxide-rattle`. Decoding accepts stored, fixed and dynamic blocks. Limit the decoder to the declared output size and the source to the exact compressed extent. Reject early end, trailing compressed bytes, incorrect logical length and stalled codec calls. Read with room for output even for an empty member, so the decoder can check the final block and CRC.

The encoder uses fixed codes and bounded lookahead. Different input chunks can produce different compressed sizes. A short write can consume only a prefix of the input. The writer holds up to 8192 encoded bytes between calls in addition to the codec state. A later write, `flush` or `finish` can surface sink errors. `flush` sends a sync marker without ending the member.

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

## Format and limits

| Input | Policy |
|---|---|
| Extents | One disk, from offset zero through the end comment, under 4,294,967,295 bytes. Records must abut, with no prefixes, overlaps, gaps, suffixes or ZIP64 sentinels. At most 65,534 entries. |
| Names | Unique nonempty UTF-8 labels, ASCII when bit 11 is clear. No NUL or final backslash. A final slash marks an empty Stored directory. Labels have no path semantics. |
| Metadata | Archive comments are bytes. Entry comments are UTF-8 when bit 11 is set. Validate extra field framing, reject IDs 0x0001, 0x7075 and 0x9901 and skip other fields. Ignore permissions, versions, timestamps and external attributes. |
| Data | Equal packed and plain sizes for Stored. Exactly one raw stream for DEFLATE. With bit 3 set, require zero fields in the local header and an exact 12- or 16-byte descriptor. Determine the width from offsets, even when the CRC equals the optional signature. |
| Limits | Set `entries`, `member_bytes`, `total_bytes` and `metadata_bytes`. The two data budgets apply to uncompressed sizes. Metadata includes the archive comment and variable name, extra and comment bytes on the wire, counting local and central copies. These limits do not bound process memory or repeated reads. |

## Benchmarks

Time per MiB of plain data for an archive of 16 members of 64 KiB of text-like data, and the lower the better. `Rust` is
zip 9.10.0 with flate2 and zlib-rs at the default level, compiled by rustc 1.97 with LTO. Rattle always assumes AVX2, and
the last column lets rustc assume it too.

| Operation | This crate | Rust | Rust with AVX2 |
|:--|--:|--:|--:|
| Write, Stored | 10.7 ms | **0.14 ms** | 0.14 ms |
| Read, Stored | 10.9 ms | **0.11 ms** | 0.11 ms |
| Write, DEFLATE | 73.2 ms | 63.3 ms | **62.0 ms** |
| Read, DEFLATE | 53.0 ms | **3.7 ms** | 5.0 ms |
| Archive with DEFLATE | 651,356 bytes | **339,287 bytes** | 339,287 bytes |

Best of 15 runs, three times, on a shared cloud machine (Intel Xeon at 2.2 GHz) under heavy load from other builds, so
small differences mean little. This port is much slower. Stored members spend nearly all their time in the CRC, which
`zip_crc` computes one bit at a time. The encoder uses only fixed Huffman codes, so its archives are larger. Reading
DEFLATE is about ten times slower than zlib-rs. `bazel-bin/bench/bench` and `cargo run --release` in `bench/rust` run
the two programs.

## Formal verification

See [SOUNDNESS.md](SOUNDNESS.md) for the AnTT models, trust boundary and value controls. Individual contracts are total. There is no whole-archive validity or interoperability theorem.

## Comparison

The locked zip 9.10.0 oracle uses flate2 with zlib-rs. It writes 33 cases twice, once with a seekable sink and once as a stream, for each of the Stored-only and mixed profiles. The linked replay compares 132 archives with five transfer limits (1, 2, 17, 513 and 8192 bytes). A test reader traps if indexing requests any byte of a valid member body.

On Linux the linked replay passed all 660 schedules. The fixtures included 448 upstream DEFLATE members, four starting with a dynamic block. The reverse comparison read all 660 rebuilt archives through upstream zip and matched directory order, names, comments, methods, checksums and content. Only the forward check compares physical offsets and packed sizes. Additional tests cover signed and unsigned descriptors, reordered records, CRC failure after zero bytes, truncation, extra compressed data, interrupted and failing sinks, repeated flushes and budget boundaries. The tests hold their generated fixtures in memory.

GPL-3.0-only. See [third party notices](THIRD_PARTY.md) and [contributing](CONTRIBUTING.md).
