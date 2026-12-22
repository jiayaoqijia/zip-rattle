---
name: zip-rattle
description: Use the zip-rattle Stored and DEFLATE ZIP32 reader, writer and Rattle record proofs. Apply when editing this port, verifying a member, or adapting its seekable archive API.
---

Read README.md, SOUNDNESS.md and SECURITY.md. The archive API in zip/src is Rust. The seven zip_* targets, and crc32fast copied from crc32fast-rattle, provide total Rattle functions. zip_crc::update runs crc32fast's table code under zip_crc's own contract. Keep the formal claims local to their contracts.

* Set all four Limits before opening or writing. Treat names as labels and never extract paths.
* Prefer by_index for directory order. by_name compares exact strings. Keep reads provisional until a nonempty-buffer EOF or finish succeeds. Skipping an entry leaves it unchecked.
* Choose start_file for Stored or start_deflated_file for raw DEFLATE. Use write_all and finish. Flush the returned sink before use. Discard partial output on errors.
* Preserve both profiles. Reject trailing compressed bytes and require exact output size. Check both root module pins. Do not turn on other compression methods in the predicate alone.
* On x86-64 Linux run the complete Quickstart, including upstream readback. A proof verdict requires bazel build with exit zero. Include value-changing controls for modified contracts and rerun unmodified.
