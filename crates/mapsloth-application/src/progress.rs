//! Telling how far long work is, and stopping it (ADR-0137): work that
//! takes a while calls back with how far it is, and the answer says
//! whether to go on. `?` stops it with the work's own error.

use std::fmt;

/// The user stopped the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("cancelled")
    }
}

impl std::error::Error for Cancelled {}

/// Hears `(done, total)`; an error stops the work.
pub type Progress<'a> = dyn FnMut(usize, usize) -> Result<(), Cancelled> + 'a;

/// Hears each step, in words, and how much of all is done (0 to 1; `None`:
/// can't be told); an error stops the work.
pub type Steps<'a> = dyn FnMut(&str, Option<f32>) -> Result<(), Cancelled> + 'a;

/// For work nobody watches: always goes on.
pub fn unwatched(_: usize, _: usize) -> Result<(), Cancelled> {
    Ok(())
}
