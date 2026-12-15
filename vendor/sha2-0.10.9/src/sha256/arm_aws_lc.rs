//! SHA-256 on 32-bit ARM Android through aws-lc's assembly.
//!
//! Local patch of Proton Stream (see `vendor/README.md`). On 32-bit ARM this
//! crate only has its portable code, which on an Android TV's chip hashes
//! about ten times slower than aws-lc's assembly. aws-lc picks the ARMv8 SHA-2
//! instructions when the CPU has them, NEON or plain ARMv4 code when not.

pub(crate) fn compress(state: &mut [u32; 8], blocks: &[[u8; 64]]) {
    if blocks.is_empty() {
        return;
    }
    // SAFETY: CRYPTO_library_init only reads the CPU's capabilities, once.
    // `state` is the eight-word SHA-256 state, and `blocks` is
    // `blocks.len()` whole 64-byte blocks, which is what aws-lc reads.
    unsafe {
        aws_lc_sys::CRYPTO_library_init();
        aws_lc_sys::SHA256_TransformBlocks(state.as_mut_ptr(), blocks.as_ptr().cast(), blocks.len());
    }
}
