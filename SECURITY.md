# Security

This research preview has no production security review. Use controlled sources, low limits and independent limits on memory, CPU, time and total I/O. The caller supplies a stable, seekable source that obeys Rust I/O contracts. Replacing bytes after open invalidates structural checks.

* Treat every name as untrusted data. Labels can contain absolute names, control characters and `..`. Never turn them into filesystem paths or shell input. No extraction API exists.
* The metadata budget counts variable fields. The in-memory index, copies, fixed records and a footer search buffer of up to 65,557 bytes cost additional memory. Repeated reads can process more than the total declared bytes.
* A small compressed member can require large output and CPU. Choose conservative uncompressed byte limits, a separate bound on the input source, and a time limit for both indexing and decoding. ZIP32 boundaries alone permit gigabytes. Never recursively process arbitrary member data.
* The reader can return a full member before checking its checksum. Check EOF with a nonempty buffer, finish the member or call verify_all. Discard provisional bytes on error. CRC-32 does not establish authenticity.
* Footer disambiguation is exact to this profile. A later plausible end record inside an earlier comment can shadow that earlier one. No recovery or fallback occurs. Malformed input can cause reads at offsets that a different interpretation considers payload.
* Write to a fresh sink at offset zero. A hard write failure can leave a partial archive and poisons the writer. Finish can fail late when serializing the directory or detecting an ambiguous comment. Publish output only after finish and sink flush both succeed.
* Report suspected security issues privately to the repository owner. Do not include sensitive archives.
