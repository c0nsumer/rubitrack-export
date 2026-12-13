//! Export a rubiTrack 6 library as one GPX file per activity plus a metadata
//! CSV, in the form `hotpot import <dir> --join <csv>` reads.

pub mod archive;
pub mod convert;
pub mod gpx;
pub mod library;

#[cfg(test)]
mod testutil;
