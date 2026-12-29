# Fuzz targets

[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) targets for the readers of files that come
from outside: archive catalogs and members (`archive`), thumbnails (`thumbnail`), drawn models
(`drawing`), sidecars (`sidecar`), model web pages (`webpage`), path patterns (`path_pattern`).
They need a nightly toolchain and `cargo install cargo-fuzz`, so they run only by hand:

```bash
cd rust/fuzz
cargo +nightly fuzz run archive -- -max_total_time=600
```

This folder is not a member of the workspace: ordinary builds and checks never compile it.
The quick, stable counterpart runs in every `cargo test`: `stl-core/tests/mutations.rs`
(seeded mutations of real files; `STL_MUTATIONS=<n>` runs more). A crash found here becomes
an ordinary test of its reader, with the input in `stl-core/tests/data/`.

The `thumbnail` target decodes AVIF in its own process: `rav1d` aborts on some damaged
pictures (the server decodes them in its `avif-decode` helper for that reason), so expect
those as crashes and look for others.
