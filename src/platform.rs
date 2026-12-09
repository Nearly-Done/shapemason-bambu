//! What the plugin needs from the platform it runs on: randomness for part ids and today's date.
//! Natively both come from the OS through `std`. On wasm32 (the web build, in a browser worker)
//! `std` has neither, so the worker supplies them as two imports from the `host` module:
//! `random(ptr, len)` fills `len` bytes at `ptr` from `crypto.getRandomValues`, and `now()` gives
//! `Date.now()` in milliseconds (`web/worker.js`).

/// A random (version 4) UUID.
#[cfg(not(target_arch = "wasm32"))]
pub fn new_uuid() -> uuid::Uuid {
    uuid::Uuid::new_v4()
}

/// Whole days since 1970-01-01, UTC.
#[cfg(not(target_arch = "wasm32"))]
pub fn days_since_epoch() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 86_400).unwrap_or(0) as i64
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "host")]
unsafe extern "C" {
    #[link_name = "random"]
    fn host_random(ptr: *mut u8, len: usize);
    #[link_name = "now"]
    fn host_now() -> f64;
}

/// A random (version 4) UUID, from bytes the worker draws.
#[cfg(target_arch = "wasm32")]
pub fn new_uuid() -> uuid::Uuid {
    let mut bytes = [0u8; 16];
    // SAFETY: the import writes exactly `len` bytes at `ptr`, which is this live local array.
    unsafe { host_random(bytes.as_mut_ptr(), bytes.len()) };
    uuid::Builder::from_random_bytes(bytes).into_uuid()
}

/// Whole days since 1970-01-01, UTC, from the worker's clock.
#[cfg(target_arch = "wasm32")]
pub fn days_since_epoch() -> i64 {
    // SAFETY: the import takes nothing and returns a number.
    let ms = unsafe { host_now() };
    (ms / 86_400_000.0).floor() as i64
}
