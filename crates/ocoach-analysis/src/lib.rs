//! Replay analysis for O!Coach.
//!
//! One call to [`analyze`] turns a replay and its `.osu` file into an
//! [`Analysis`]: every object's judgement and timing offset, unstable rate,
//! the cause of each miss, 100, 50 and slider break, the local pattern around
//! it, aim heatmap points, pp numbers and difficulty strains.
//!
//! Everything here is pure computation over bytes the caller already read;
//! this crate never opens files itself.

pub mod analysis;
pub mod difficulty;
pub mod heatmap;
pub mod judge;
pub mod map;
pub mod patterns;
pub mod pp;
pub mod stats;

pub use analysis::{analyze, Analysis, AnalysisError, AnalysisOptions, ENGINE_VERSION};
