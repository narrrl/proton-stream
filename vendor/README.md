# Patched crates

Copies of crates.io crates with a local change, applied through
`[patch.crates-io]` in `.cargo/config.toml`. Each copy is the published
release, unchanged except for what is listed here.

## sha2 0.10.9 and 0.11.0

On 32-bit ARM, `sha2` has only its portable code. Android TVs mostly run
32-bit Android, often on chips that have the ARMv8 SHA-2 instructions, and
opening a library hashes a lot: every file key is unlocked by an S2K
derivation, and every signature is checked. On a TCL TV (Realtek RTD285O,
Android 11, armeabi-v7a), hashing 64 MiB took:

| | `sha2` | aws-lc |
|---|---|---|
| SHA-256 | 2.19 s | 0.19 s |
| SHA-512 | 4.42 s | 1.24 s |

So on `target_arch = "arm"` with `target_os = "android"`, both copies hash
through aws-lc (`src/sha256/arm_aws_lc.rs`, `src/sha512/arm_aws_lc.rs`).
aws-lc is already linked into the Android library through rustls, and it
picks the SHA-2 instructions, NEON or plain ARMv4 code from what the CPU
reports, so a chip without them still works. Every other target builds the
crate exactly as published.

The change in each copy:

- `src/sha256.rs`, `src/sha512.rs`: one `cfg` branch selecting the module.
- `src/sha256/arm_aws_lc.rs`, `src/sha512/arm_aws_lc.rs`: the module.
- `Cargo.toml`: `aws-lc-sys` as a dependency on that target only, without
  its default features, as aws-lc-rs takes it.
- `Cargo.lock`, `.cargo_vcs_info.json` and `Cargo.toml.orig` removed.

## Dropping a patch

Delete the copy and its line in the `[patch.crates-io]` table of
`.cargo/config.toml`.
