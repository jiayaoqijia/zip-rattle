# Third-party notices

The archive adapter and Rattle implementations are GPL-3.0-only. The format reference is [PKWARE APPNOTE](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT), particularly sections 4.3 and 4.4.

The separate compatibility oracle links [zip 9.10.0](https://crates.io/crates/zip/9.10.0), distributed under the [MIT license](licenses/zip-MIT). Its crates.io archive SHA-256 is `9fffaf455379727f22cc7e9c3cbb53957829e61d7d92d8462d626e7f9114d304`. Cargo.lock in tests/oracle pins the comparison dependencies. The library uses none of those crates for archive processing.

Method 8 links the separate GPL-3.0-only `miniz_oxide-rattle` repository at revision `868144478e1e6e6c66d43946e396bb12c7f7e350`. See its THIRD_PARTY.md and SOUNDNESS.md for codec dependencies and proof limits.

Build using the separate [Rattle compiler and standard library](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56).
