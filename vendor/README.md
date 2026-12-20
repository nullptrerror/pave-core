# Vendored crates

Third-party Rust crates built from source with local PAVE patches. Every vendored
crate preserves its upstream `LICENSE` file(s) and documents its upstream version
and local patches in `PATCHES.md`. All `unsafe` code in `pave-core` is isolated
strictly inside `vendor/`.

| Crate | Upstream version | Upstream licence | Patch notes |
| --- | --- | --- | --- |
| `vendor/lopdf` | `lopdf 0.45.0` | `MIT` | [vendor/lopdf/PATCHES.md](lopdf/PATCHES.md) |
| `vendor/zune-jpeg` | `zune-jpeg 0.4.21` | `MIT OR Apache-2.0 OR Zlib` | [vendor/zune-jpeg/PATCHES.md](zune-jpeg/PATCHES.md) |
