//! SHA-512 on 32-bit ARM Android through aws-lc's assembly.
//!
//! Local patch of Proton Stream (see `vendor/README.md`). This crate's
//! portable code does 64-bit arithmetic in pairs of 32-bit registers on
//! 32-bit ARM; aws-lc's assembly uses NEON where the CPU has it, which is
//! about three and a half times faster on an Android TV's chip.

pub(crate) fn compress(state: &mut [u64; 8], blocks: &[[u8; 128]]) {
    if blocks.is_empty() {
        return;
    }
    let mut context = aws_lc_sys::SHA512_CTX::default();
    context.h = *state;
    for block in blocks {
        // SAFETY: CRYPTO_library_init only reads the CPU's capabilities,
        // once. SHA512_Transform reads one 128-byte block and updates
        // `context.h`, which holds the state.
        unsafe {
            aws_lc_sys::CRYPTO_library_init();
            aws_lc_sys::SHA512_Transform(&mut context, block.as_ptr());
        }
    }
    *state = context.h;
}
