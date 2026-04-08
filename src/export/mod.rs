//! Export optimization results to structured formats
//!
//! This module provides JSON-serializable data structures that aggregate
//! circuit information and telemetry for UI consumption.

mod optimization_result;

pub use optimization_result::{
    OptimizationResult, ResultMetadata, CircuitSnapshot,
    GateCount, build_result
};
