//! A tiny wasm module that derives Taishan's Argon2id verifier off the app's main wasm heap.
//!
//! The browser worker allocates the password, salt and output in this module's memory, calls
//! [`taishan_kdf_derive`], then closes the worker. The 64 MiB Argon2 workspace therefore never
//! grows the reader's heap.

use argon2::{Algorithm, Argon2, Params, Version};

/// KiB of Argon2 workspace, matching the native verifier and the server contract.
pub const MEMORY_KIB: u32 = 64 * 1024;
/// Argon2 passes, matching the native verifier and the server contract.
pub const ITERATIONS: u32 = 3;
/// The verifier bytes the server stores as a hash.
pub const OUTPUT_LEN: usize = 32;

/// Allocates `len` bytes for the worker to write its input into.
#[unsafe(no_mangle)]
pub extern "C" fn taishan_kdf_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::NonNull::<u8>::dangling().as_ptr();
    }
    let mut bytes = Vec::<u8>::with_capacity(len);
    let ptr = bytes.as_mut_ptr();
    std::mem::forget(bytes);
    ptr
}

/// Frees memory returned by [`taishan_kdf_alloc`].
///
/// The wasm ABI cannot mark this `unsafe` without changing the exported signature the browser
/// worker calls; the safety contract is the caller's, as with `taishan_kdf_derive`.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn taishan_kdf_dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    // SAFETY: `ptr` came from `taishan_kdf_alloc(len)`, which allocated exactly `len` bytes.
    unsafe {
        drop(Vec::from_raw_parts(ptr, 0, len));
    }
}

/// Derives the 32-byte verifier into `out_ptr`. Returns 0 on success, 1 for a bad salt length,
/// 2 for a null pointer, or 3 when Argon2 rejects its parameters.
///
/// # Safety
/// `password_ptr`, `salt_ptr` and `out_ptr` must point to readable/writable memory of the given
/// lengths in this module's linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn taishan_kdf_derive(
    password_ptr: *const u8,
    password_len: usize,
    salt_ptr: *const u8,
    salt_len: usize,
    out_ptr: *mut u8,
) -> i32 {
    if password_ptr.is_null() || salt_ptr.is_null() || out_ptr.is_null() {
        return 2;
    }
    if salt_len != 16 {
        return 1;
    }
    // SAFETY: the caller passes input ranges in this module's linear memory.
    let password = unsafe { std::slice::from_raw_parts(password_ptr, password_len) };
    // SAFETY: the salt length is checked above.
    let salt = unsafe { std::slice::from_raw_parts(salt_ptr, salt_len) };
    let Ok(params) = Params::new(MEMORY_KIB, ITERATIONS, 1, Some(OUTPUT_LEN)) else {
        return 3;
    };
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut verifier = [0u8; OUTPUT_LEN];
    if argon
        .hash_password_into(password, salt, &mut verifier)
        .is_err()
    {
        return 3;
    }
    // SAFETY: the caller guarantees `out_ptr` has room for 32 bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(verifier.as_ptr(), out_ptr, OUTPUT_LEN);
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn derive(password: &[u8], salt: &[u8; 16]) -> [u8; OUTPUT_LEN] {
        let mut out = [0u8; OUTPUT_LEN];
        let code = unsafe {
            taishan_kdf_derive(
                password.as_ptr(),
                password.len(),
                salt.as_ptr(),
                salt.len(),
                out.as_mut_ptr(),
            )
        };
        assert_eq!(code, 0);
        out
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn derives_the_taishan_verifier() {
        let out = derive(b"lanternlight", &[0x11; 16]);
        assert_eq!(
            hex(&out),
            "2c3d6e8be444e17cfc3838957d40739ba04342a4a346317cce1a6580bbb4f72b"
        );
    }

    #[test]
    fn rejects_a_salt_that_is_not_sixteen_bytes() {
        let mut out = [0u8; OUTPUT_LEN];
        let code = unsafe {
            taishan_kdf_derive(
                b"lanternlight".as_ptr(),
                12,
                b"short".as_ptr(),
                5,
                out.as_mut_ptr(),
            )
        };
        assert_eq!(code, 1);
    }
}
