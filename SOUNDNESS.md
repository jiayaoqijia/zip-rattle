# Verification boundary

The seven `zip_*` Rattle libraries and the copied `crc32fast` use `#![total]` for x86-64 Linux. Each library contains its own source, AnTT model and proof target. The model uses natural numbers and lists, including for the bits of the reflected CRC polynomial. A successful `bazel build //...` checks the contracts and builds the Rust adapter and linked executables. Executing the tests is separate.

| Target | Contract scope |
|---|---|
| [zip_le](zip_le/specs/Lib.antt) | Exact little-endian 16- and 32-bit emitters and optional reads at arbitrary offsets. Successful reads have enough bytes and fit their integer type. |
| [zip_header](zip_header/specs/Lib.antt) | Fixed signatures and offsets for the two header types, lengths, local origin, single-disk guard and one bounded extra field. Successful extra reads advance by at least four bytes. Use the length projections with the signature check. |
| [zip_emit](zip_emit/specs/Lib.antt) | Exact bytes and widths for 30-byte local, 46-byte central and 22-byte end records before variable fields. Callers supply valid field values. |
| [zip_layout](zip_layout/specs/Lib.antt) | Bounded addition, single-disk end candidate predicate, count and extent checks and exact gap width to a supplied neighbor. |
| [zip_data](zip_data/specs/Lib.antt) | Flag and method predicate, agreement with local fields, 12- and 16-byte descriptor validation and exact signed encoding. The archive adapter enables the DEFLATE predicate. For one codec report, `progress` rejects overspending either extent and rejects a nonfinal call making no progress. A successful result conserves both counts. Success at stream end requires both remainders to be zero. |
| [zip_crc](zip_crc/specs/Lib.antt) | Register starts at all ones, advances by eight reflected bit steps per byte and ends with a complement. The result of updating an arbitrary chunk can be resumed on any suffix, yielding the same register as folding over the concatenation. `update` runs crc32fast-rattle's table code. [The proof](zip_crc/proofs/Lib.antt) that crc32fast's `register` equals `fold` on every list is by induction, with one lemma for a single bit step. |
| [crc32fast](crc32fast/specs/Lib.antt) | Copied unchanged from crc32fast-rattle: slicing by 16 with tables that the proofs check against its own bit-at-a-time definition. |
| [zip_budget](zip_budget/specs/Lib.antt) | Checked member growth and a two-counter state machine. A rejected charge changes neither counter. A successful charge conserves the two original amounts as remaining plus spent. |

## Trusted and tested components

The [reader](zip/src/reader.rs) and [writer](zip/src/writer.rs) use these contracts through ordinary Rust calls. Tests cover their parser loops, sorted extent traversal, budget placement, buffers, labels, I/O, error propagation and support for the upstream subset. There is no formal proof that the Rust code chooses the right offsets, passes the right model arguments or calls the checksum and budget functions at the right times. There is no formal theorem relating the AnTT model to PKWARE APPNOTE or Rust zip.

The pinned `miniz_oxide-rattle` decoder and encoder bring their own partial proof boundary. This repository does not prove the DEFLATE algorithm, the completeness of the codec reports or their association with the right ZIP member. The driver relies on the decoder to enforce the configured output limit and to return the exact amount consumed. The Rust code supplies those reports to the proved progress check.

Trust includes the hand-written specifications, Rattle and AnTT toolchain, standard library contracts, generated code, Rust and the operating environment. Allocation, exhaustion and arbitrary I/O failures lie outside the totality claims. A `.dev` target or interrupted build gives no proof verdict.

## Value controls

[The first 18 checked substitutions](evidence/controls.tsv) each left at least one open return goal under the original contract. Eleven originated in independent review. The first twelve were tested at the Stored checkpoint. The next six were checked with DEFLATE enabled. Apply one row at a time to a disposable checkout, replace the unique old fragment with the new one and run `bazel build //TARGET` where TARGET is the first directory in the file column. Require a failed value obligation, restore the source and recheck. A prior interrupted checksum build was excluded. The successful rerun of that control exposed the open return goal recorded in the table. The controls span all seven targets. After `zip_crc` moved to crc32fast-rattle's code, seven more rows (`crc32fast change`) were checked the same way, in every function of `zip_crc`, which makes 25. The earlier row for `finish` was planted again and refused again. A change in crc32fast's own tail loop was refused only inside one of crc32fast's proofs and is not listed. A harmless twin in `update` was accepted, and the unchanged tree rebuilt with exit status 0.
