//! Optimization telemetry and instrumentation
//!
//! This module provides comprehensive telemetry capture for the optimization pipeline,
//! exposing all egg library features for rich UI consumption.

mod telemetry;
mod egg_stats;
mod multi_extraction;
mod egraph_analysis;

pub use telemetry::{
    OptimizationTelemetry, Stage2Telemetry,
    capture_telemetry, capture_stage1, capture_stage2,
};
pub use egg_stats::{
    EggSaturationStats, IterationStats, RuleSummary, EGraphSize,
    extract_egg_stats
};
pub use multi_extraction::{ExtractionResult, extract_multiple_strategies};
pub use egraph_analysis::{EGraphStructure, EClassInfo, analyze_egraph, egraph_to_dot};
