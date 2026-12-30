//! Phonon protocol core: the reference implementation (DECISIONS H1), first ported from a
//! Python prototype (the port's log: docs/history/core-plan-2026-11.md; the prototype at
//! the tag python-reference-last).
//!
//! Each module cites the PROTOCOL section it implements; the on-air format is specified in
//! docs/PROTOCOL.md, and what must match bit for bit is in docs/ARCHITECTURE.md 2. The
//! layers, threads and rules of this crate: docs/ARCHITECTURE.md.
//!
//! Rust notes for the reader new to it:
//! - `pub` = visible outside the module; everything else is private.
//! - `&[u8]` is a borrowed byte slice (like a pointer + length in C, but checked);
//!   `Vec<u8>` is an owned, growable byte array.
//! - `Option<T>` is "a T or nothing" (`Some(x)` / `None`), like a nullable pointer;
//!   `Result<T, E>` is "a T or an error E": an error the caller must look at.

pub mod analog;
pub mod av1;
pub mod av1_picture;
pub mod bilevel_picture;
pub mod cancel;
pub mod channel;
pub mod chase;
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
pub mod jbig2;
pub mod jscc;
pub mod ldpc;
pub mod ldpc_nr;
pub mod link;
pub mod live;
pub mod link_ear;
pub mod mfsk;
pub mod modems;
pub mod ogg;
pub mod ofdm;
pub mod ofdm_rx;
pub mod packet;
pub mod picture;
pub mod polar;
pub mod probe;
pub mod profile;
pub mod receiver;
pub mod resample;
pub mod rounds;
pub mod rs;
pub mod rx;
pub mod rx_status;
pub mod segment;
pub mod signals;
pub mod signing;
pub mod store;
pub mod stream;
pub mod stream_mfsk;
pub mod slow;
pub mod sstv;
pub mod sync;
pub mod tables;
pub mod tone_track;
pub mod tx;
pub mod tx_stream;
pub mod ultra;
pub mod video;
pub mod wav;
mod whole;
pub mod wiener;
