<img src="docs/logo.svg" width="90" alt="ZIP record pointer">

# zip-rattle

**Private checkpoint, ZIP32 Stored only.** Open an archive over `Read + Seek`, select members by name or index and read one piece at a time. Write new archives to a forward-only `Write` sink. This partial port of [zip 9.10.0](https://crates.io/crates/zip/9.10.0) requires explicit resource budgets. The interface differs from upstream.

**No DEFLATE, ZIP64, encryption, extraction or spanning.** Seven Rattle libraries specify record operations, checksum and budget updates. The Rust archive API and its I/O sequencing have tests only. Research preview, unaudited. Use controlled inputs and review [security limits](SECURITY.md) first.

## Quickstart

Use x86-64 Linux, Bazel 9.3.1, Rust 1.97 and a built [Rattle checkout](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56) next to this repository. In the repository root run

```bash
set -eu
bazel build //...
bazel-bin/example/example
mkdir -p build
cargo run --locked --release --manifest-path tests/oracle/Cargo.toml > build/input
bazel-bin/tests/replay/replay build/input build/output
cargo run --locked --release --manifest-path tests/oracle/Cargo.toml -- check < build/output
```

The [example](example/src/main.rs) writes two records, seeks to the second by name, reads only its prefix and drains the rest to check the checksum. It then checks the first member by index. Link the public target `//zip:zip` in a Rattle binary with a Rust entry point.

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
* `by_index` and `by_name` borrow the archive exclusively. Treat bytes as provisional through the last successful payload read. A further read with room for data checks CRC at EOF. `ZipFile::finish` drains and checks the member. Dropping it can leave data unchecked. `verify_all` drains each entry.
* `ZipWriter::new_stream(sink, limits, archive_comment)` starts at logical position zero. Use `start_file(name, comment)` and `write_all` for each file, or `add_directory` with a trailing slash. Starting another member closes the previous one. Files get signed 16-byte descriptors. Directory entries are empty.
* Call `finish()` and flush the returned sink. Finish refuses a later plausible end record inside the footer and comment. Discard incomplete output on failure.

## Format and limits

| Input | Policy |
|---|---|
| Extents | One disk, from offset zero through the end comment, under 4,294,967,295 bytes. Records must abut, with no prefixes, overlaps, gaps, suffixes or ZIP64 sentinels. At most 65,534 entries. |
| Names | Unique nonempty UTF-8 labels, ASCII when bit 11 is clear. No NUL or final backslash. A final slash marks an empty directory. Labels have no path semantics. |
| Metadata | Archive comments are bytes. Entry comments are UTF-8 when bit 11 is set. Validate extra field framing, reject IDs 0x0001, 0x7075 and 0x9901 and skip other fields. Ignore permissions, versions, timestamps and external attributes. |
| Data | Stored, equal packed and plain sizes. With bit 3 set, require zero fields in the local header and an exact 12- or 16-byte descriptor. Determine the width from offsets, even when the CRC equals the optional signature. |
| Limits | Set `entries`, `member_bytes`, `total_bytes` and `metadata_bytes`. Metadata includes the archive comment and variable name, extra and comment bytes on the wire, counting local and central copies. These limits do not bound process memory or repeated reads. |

## Formal verification

See [SOUNDNESS.md](SOUNDNESS.md) for the AnTT models, trust boundary and value controls. Individual contracts are total. There is no whole-archive validity or interoperability theorem.

## Comparison

The locked upstream oracle builds 33 cases with both seekable and streaming writers. The linked replay compares names, comments, offsets, CRCs, member contents and access order with short reads and writes. On Linux, all 330 replays passed across the 66 archives and five transfer limits (1, 2, 17, 513 and 8192 bytes). Each replay produced identical output to the other transfer limits for that archive. The upstream reader accepted all 66 rebuilt archives and matched the original member data and selected metadata. Additional checks cover unsigned descriptors, reordered records, corruption, truncation, failing sinks and budget boundaries. Fixture generation and replay buffer their trusted test data in memory.

GPL-3.0-only. See [third party notices](THIRD_PARTY.md) and [contributing](CONTRIBUTING.md).
