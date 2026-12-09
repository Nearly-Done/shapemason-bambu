//! The Bambu Lab plugin as a WebAssembly module for a browser worker (spec/web.md).
//!
//! The module has no JavaScript bindings generator behind it: `web/worker.js` drives these plain
//! exports, and supplies the two imports in `shapesetter_bambu::platform` (`host.random`,
//! `host.now`). Strings cross as UTF-8 bytes: the worker writes its input into memory from
//! [`alloc`], calls a function with the pointer and length, frees the input with [`dealloc`], and
//! reads the function's output (`len` bytes at [`output`]) before the next call.
//!
//! | Export | Does |
//! | --- | --- |
//! | `handle(ptr, len) -> len` | Answers one protocol request message; the output is the response message |
//! | `pack_needed(ptr, len) -> len` | The preset pack the request needs first (its path under the presets base URL), or 0 when none |
//! | `add_pack(ptr, len) -> len` | Adds a pack file's bytes: 0 when added, else the length of the reason it was refused (the output) |
//!
//! Copyright (C) 2026 Nearly Done. Licensed under the GNU AGPL v3.0 only; see NOTICE.md.

#![cfg(target_arch = "wasm32")]

use std::cell::RefCell;

use shapesetter_bambu::plugin::Bambu;

thread_local! {
    static PLUGIN: RefCell<Option<Bambu>> = const { RefCell::new(None) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn with_plugin<R>(f: impl FnOnce(&mut Bambu) -> R) -> R {
    PLUGIN.with_borrow_mut(|p| f(p.get_or_insert_with(Bambu::web)))
}

fn set_output(bytes: Vec<u8>) -> usize {
    let len = bytes.len();
    OUTPUT.set(bytes);
    len
}

/// # Safety
/// `ptr` and `len` must describe `len` readable bytes, as written into memory from [`alloc`].
unsafe fn input<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len == 0 {
        return &[];
    }
    // SAFETY: the caller's contract.
    unsafe { std::slice::from_raw_parts(ptr, len) }
}

/// Room for `len` bytes of input; free it with [`dealloc`].
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// # Safety
/// `ptr` must come from [`alloc`] with the same `len`, and be freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    // SAFETY: the caller's contract; an `alloc` buffer is a forgotten Vec of capacity `len`.
    drop(unsafe { Vec::from_raw_parts(ptr, 0, len) });
}

/// Where the last call's output starts.
#[unsafe(no_mangle)]
pub extern "C" fn output() -> *const u8 {
    OUTPUT.with_borrow(|o| o.as_ptr())
}

/// Answer one request message. Text that isn't UTF-8 is answered as a request that isn't one.
///
/// # Safety
/// `ptr` and `len` must describe the message's bytes, written into memory from [`alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn handle(ptr: *const u8, len: usize) -> usize {
    // SAFETY: the caller's contract.
    let message = std::str::from_utf8(unsafe { input(ptr, len) }).unwrap_or("");
    let response = with_plugin(|p| shapesetter_protocol::serve::handle(p, message));
    set_output(serde_json::to_vec(&response).expect("a response always serialises"))
}

/// The preset pack this request needs before [`handle`] can answer it; 0 when none.
///
/// # Safety
/// As [`handle`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pack_needed(ptr: *const u8, len: usize) -> usize {
    // SAFETY: the caller's contract.
    let message = std::str::from_utf8(unsafe { input(ptr, len) }).unwrap_or("");
    set_output(with_plugin(|p| p.pack_needed(message)).unwrap_or_default().into_bytes())
}

/// Add a preset pack: 0 when added, else the length of the reason it was refused (the output).
///
/// # Safety
/// `ptr` and `len` must describe the pack file's bytes, written into memory from [`alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn add_pack(ptr: *const u8, len: usize) -> usize {
    // SAFETY: the caller's contract.
    let bytes = unsafe { input(ptr, len) };
    match with_plugin(|p| p.add_pack(bytes)) {
        Ok(_) => set_output(vec![]),
        Err(e) => set_output(format!("{e}.").into_bytes()),
    }
}
