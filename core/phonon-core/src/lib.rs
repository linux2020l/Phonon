//! Phonon protocol core: the Rust port of the Python reference (`python/phonon/`).
//!
//! Each module mirrors one Python module and says which one; the on-air format is
//! specified in docs/PROTOCOL.md and must match the reference bit for bit (CORE.md 7).
//! Ported so far (CORE.md 11): stage 1 (the format-stable leaves), stage 2 (LDPC, RS),
//! stage 3 (OFDM / FSK TX and RX, sync, header, doppler, ultra).
//!
//! Rust notes for the reader new to it:
//! - `pub` = visible outside the module; everything else is private.
//! - `&[u8]` is a borrowed byte slice (like a pointer + length in C, but checked);
//!   `Vec<u8>` is an owned, growable byte array.
//! - `Option<T>` is "a T or nothing" (`Some(x)` / `None`), used where Python returns None;
//!   `Result<T, E>` is "a T or an error E", used where Python raises.

pub mod analog;
pub mod cancel;
pub mod channel;
pub mod crc;
pub mod crypto;
pub mod demap;
pub mod doppler;
pub mod echo;
pub mod filedata;
pub mod fountain;
pub mod hash;
pub mod header;
pub mod image;
pub mod interleave;
pub mod jscc;
pub mod ldpc;
pub mod ogg;
pub mod ofdm;
pub mod ofdm_rx;
pub mod packet;
pub mod picture;
pub mod probe;
pub mod profile;
pub mod receiver;
pub mod resample;
pub mod rs;
pub mod rx;
pub mod rx_status;
pub mod segment;
pub mod signals;
pub mod signing;
pub mod store;
pub mod stream;
pub mod sstv;
pub mod sync;
pub mod tables;
pub mod tx;
pub mod tx_stream;
pub mod ultra;
pub mod wav;
