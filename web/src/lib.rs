//! Three functions for a page, without a tool between Rust and JavaScript:
//!
//! 1. `room(n)` gives a place for `n` bytes, where the page writes the list.
//! 2. `check(place, n)` gives the place of the answer: four bytes with its
//!    length, then JSON, `{"html": "..."}` or `{"error": "..."}`.
//! 3. `about()` gives, in the same way, what the tables are made from.
//!
//! The page loads the program again for every list, so nothing is given back.

use linuxfit::input;
use linuxfit::report::{Report, html};
use linuxfit::tables::Tables;
use serde_json::{Value, json};

#[unsafe(no_mangle)]
pub extern "C" fn room(length: usize) -> *mut u8 {
    Box::leak(vec![0u8; length].into_boxed_slice()).as_mut_ptr()
}

/// # Safety
///
/// `place` is from `room`, called with this `length`, and is used only once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn check(place: *const u8, length: usize) -> *const u8 {
    // SAFETY: as the caller promises.
    let bytes = unsafe { std::slice::from_raw_parts(place, length) };
    let answer = match input::decode(bytes).and_then(|text| input::read(&text)) {
        Ok(list) => json!({ "html": html::fragment(&Report::new(&Tables::built_in(), &list)) }),
        Err(error) => json!({ "error": error }),
    };
    give(&answer)
}

#[unsafe(no_mangle)]
pub extern "C" fn about() -> *const u8 {
    let tables = Tables::built_in();
    let systems: Vec<Value> =
        tables.systems.iter().map(|s| json!({ "name": s.name, "kernel": s.kernel })).collect();
    give(&json!({ "made": tables.made, "systems": systems }))
}

fn give(answer: &Value) -> *const u8 {
    let text = answer.to_string();
    let mut bytes = (text.len() as u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(text.as_bytes());
    Box::leak(bytes.into_boxed_slice()).as_ptr()
}
