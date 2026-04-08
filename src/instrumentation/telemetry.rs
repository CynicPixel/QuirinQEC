//! Telemetry capture wrapper for the optimization pipeline

use std::time::Instant;
use serde::{Serialize, Deserialize};
use crate::circuit::Circuit;
use crate::instrumentation::egg_stats::EggSaturationStats;

/// Comprehensive telemetry from the complete optimization pipeline
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizationTelemetry {
    pub egg_saturation: EggSaturationStats,
    pub total_time_ms: f64,
    pub input_gate_count: usize,
    pub output_gate_count: usize,
}

/// Capture telemetry while optimizing a circuit
///
/// This wraps the standard optimization pipeline and returns both the
/// optimized circuit and comprehensive telemetry data.
///
/// # Example
/// ```
/// use quirin::*;
/// use quirin::instrumentation::capture_telemetry;
///
/// let mut circuit = Circuit::new(3);
/// circuit.add_gate(Gate::CNOT(0, 1));
/// circuit.add_gate(Gate::CNOT(1, 2));
/// circuit.add_gate(Gate::CNOT(0, 1));
///
/// let (optimized, telemetry) = capture_telemetry(&circuit, 20);
/// println!("Optimized from {} to {} gates",
///          telemetry.input_gate_count,
///          telemetry.output_gate_count);
/// ```
pub fn capture_telemetry(
    circuit: &Circuit,
    egg_iterations: usize
) -> (Circuit, OptimizationTelemetry) {
    let start = Instant::now();
    let input_gate_count = circuit.gates().len();

    // Use instrumented optimization to capture Runner statistics
    let (optimized, runner, _root) = crate::optimize_with_egg_instrumented(circuit, egg_iterations);
    let output_gate_count = optimized.gates().len();

    let total_time_ms = start.elapsed().as_secs_f64() * 1000.0;

    // Extract egg statistics from the runner
    let egg_saturation = crate::instrumentation::extract_egg_stats(&runner);

    let telemetry = OptimizationTelemetry {
        egg_saturation,
        total_time_ms,
        input_gate_count,
        output_gate_count,
    };

    (optimized, telemetry)
}
