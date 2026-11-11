// Prevents additional console window on Windows in release, DO NOT REMOVE!!
// `#![...]` (with `!`) applies to the whole crate; `cfg_attr(cond, attr)` applies `attr` only
// when `cond` is true: here, only in release builds (no debug assertions).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `buddy_lib` is our own library crate (see [lib] name in Cargo.toml); `::` is path access.
    buddy_lib::run()
}
