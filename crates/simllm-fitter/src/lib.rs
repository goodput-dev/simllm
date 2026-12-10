//! SimLLM Profile Fitter
//!
//! This crate provides functionality for fitting SimLLM profiles
//! from production trace data. It supports:
//!
//! - Trace data import from JSON and CSV files
//! - Statistical fitting of distribution parameters
//! - Profile generation compatible with SimLLM configuration

pub mod fit;
pub mod parser;
pub mod profile;
pub mod trace;

pub use fit::{DistributionSelectionMode, FitterConfig, FitterError};
pub use profile::ProfileFitter;
pub use trace::{TraceDataset, TraceMetadata, TraceRecord};
