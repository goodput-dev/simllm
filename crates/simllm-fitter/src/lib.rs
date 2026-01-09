//! SimLLM Profile Fitter
//!
//! This crate provides functionality for fitting SimLLM profiles
//! from production trace data. It supports:
//!
//! - Trace data import from JSON and CSV files
//! - Statistical fitting of distribution parameters
//! - Profile generation compatible with SimLLM configuration

pub mod trace;
pub mod fit;
pub mod parser;
pub mod profile;

pub use trace::{TraceRecord, TraceDataset, TraceMetadata};
pub use fit::{FitterConfig, FitterError, DistributionSelectionMode};
pub use profile::ProfileFitter;
