#![forbid(unsafe_code)]

#[cfg(not(any(unix, windows)))]
compile_error!("herdr-tilish only supports Unix (Linux/macOS) and Windows platforms");

pub mod client;
pub mod config;
pub mod layout;
pub mod state;
