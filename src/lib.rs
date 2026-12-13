//! Export a rubiTrack library (version 4, 5, or 6) as one GPX or TCX file per
//! activity, with its metadata as JSON and CSV. Optionally also in the form
//! `induction import <dir> --join <csv>` reads.

pub mod archive;
pub mod convert;
pub mod gpx;
pub mod library;
pub mod meta;
pub mod tcx;

#[cfg(test)]
mod testutil;
