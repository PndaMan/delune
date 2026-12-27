//! # delune-library
//!
//! Everything that touches the music library on disk.
//!
//! - [`naming`] — file/folder naming templates with live-preview-friendly errors.
//! - [`inspect`] — audio properties and tags of downloaded files.
//! - [`verify`] — full decode and spectral transcode detection.
//! - [`import`] — planning destinations and moving files into the library.
//! - [`layout`] — working out an existing library's naming template.
//! - [`extras`] — embedded artwork and lyrics.
//! - [`rating`] — star ratings kept in files.

pub mod album_check;
pub mod album_tags;
pub mod extras;
pub mod health;
pub mod import;
pub mod inspect;
pub mod layout;
pub mod merge;
pub mod naming;
pub mod rating;
pub mod spectrogram;
pub mod splits;
pub mod tagcheck;
pub mod testing;
pub mod tidy;
pub mod trash;
pub mod typo;
pub mod verify;

#[cfg(test)]
mod fix_sweep_tests;
#[cfg(test)]
mod hit_rate_tests;

#[cfg(test)]
mod half_album_tests;
#[cfg(test)]
mod half_album_typo_tests;

pub use naming::{MultiDisc, NamingOptions, Template, TemplateError, TrackFields, Whitespace};
