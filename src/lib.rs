//! Core library for **MeowDesk** — a lightweight native desktop cat companion.
//!
//! ## Naming note
//! The user-facing app is called **MeowDesk**, while the Rust crate, binary (`meodesk`), and
//! per-OS data folders (`MeoDeskNative`, `MeoDesk`, `meodesk`) intentionally retain the original
//! `meodesk` spelling so existing users keep their saved profiles, stats, and positions across
//! updates.
//!
//! ## Architecture
//! - [`domain`]: pure state, catalog, progression, and focus rules (no OS/window dependencies).
//! - [`art`] & [`motion`]: SVG layer rasterization, caching, and cat animation physics.
//! - [`ui`]: self-contained software-rendered settings panel, break nudge, and weekly share card.
//! - [`mods`]: data-only user mod packs (JSON, SVG, WAV) with hot-reload support.
//! - [`sfx`]: low-latency mechanical keyboard and cat meow audio playback.
//! - [`platform`] & [`storage`]: OS-specific input hooks, monitors, and atomic JSON persistence.
//! - [`diag`]: size-capped, privacy-safe diagnostic log (`meodesk.log`).

pub mod art;
pub mod breaks;
pub mod diag;
pub mod domain;
pub mod meow;
pub mod mods;
pub mod motion;
pub mod peek;
pub mod platform;
pub mod sfx;
pub mod storage;
pub mod ui;
