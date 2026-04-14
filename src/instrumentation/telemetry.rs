//! Telemetry capture wrapper for the optimization pipeline

use std::time::Instant;
use serde::{Serialize, Deserialize};
use crate::circuit::Circuit;
use crate::instrumentation::egg_stats::EggSaturationStats;
use crate::Stage2Stats;

/// Comprehensive telemetry from the complete optimization pipeline
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizationTelemetry {
    pub egg_saturation: EggSaturationStats,
    pub total_time_ms: f64,
    pub input_gate_count: usize,
    pub output_gate_count: usize,
    /// Stage 2 statistics (commutation grouping + GF(2) synthesis).
    /// `None` when Stage 2 was not run (e.g. stage-1-only path).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage2: Option<Stage2Telemetry>,
}

/// Stage 2 telemetry: commutation grouping + GF(2) synthesis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stage2Telemetry {
    /// Always 0 — kept for JSON backwards compatibility with older frontends.
    /// The R4/R5 post-pass was retired when R4/R5 moved into egg as the
    /// flow-sensitive state-token rules; there is no Stage-1.5 anymore.
    pub r4_removed: usize,
    /// Number of commuting CNOT groups discovered.
    pub group_count: usize,
    /// Largest commuting group's size (CNOT count).
    pub largest_group_size: usize,
    /// Total CNOTs entering matrix synthesis (sum across all groups).
    pub cnot_count_before_synthesis: usize,
    /// Total CNOTs after matrix synthesis (sum across all groups).
    pub cnot_count_after_synthesis: usize,
    /// Wall-clock time for Stage 2 alone, in milliseconds.
    pub total_time_ms: f64,
    /// Input gate count to Stage 2 (circuit after egg + R4 post-pass).
    pub input_gate_count: usize,
    /// Output gate count after Stage 2.
    pub output_gate_count: usize,
}

/// Run Stage 1 only (egg equality saturation) and return the post-egg
/// circuit plus saturation telemetry.
///
/// This is the stage the web server exposes first. The caller can then
/// feed the returned circuit back into [`capture_stage2`] to run the
/// matrix synthesis stage.
pub fn capture_stage1(
    circuit: &Circuit,
    egg_iterations: usize,
) -> (Circuit, OptimizationTelemetry) {
    let start = Instant::now();
    let input_gate_count = circuit.gates().len();

    let (after_egg, runner, _root) =
        crate::optimize_with_egg_instrumented(circuit, egg_iterations);
    let output_gate_count = after_egg.gates().len();

    let total_time_ms = start.elapsed().as_secs_f64() * 1000.0;
    let egg_saturation = crate::instrumentation::extract_egg_stats(&runner);

    let telemetry = OptimizationTelemetry {
        egg_saturation,
        total_time_ms,
        input_gate_count,
        output_gate_count,
        stage2: None,
    };

    (after_egg, telemetry)
}

/// Run Stage 2 only (commutation grouping + GF(2) synthesis) on a circuit
/// that has already passed through Stage 1.
///
/// R4/R5 are now egg rules, so there is no Stage-1.5 post-pass: the circuit
/// that comes out of Stage 1 feeds straight into the GF(2) synthesiser.
///
/// Returns the final optimized circuit and a standalone Stage 2 telemetry
/// record (not wrapped in [`OptimizationTelemetry`]).
pub fn capture_stage2(circuit_after_egg: &Circuit) -> (Circuit, Stage2Telemetry) {
    let start = Instant::now();
    let input_gate_count = circuit_after_egg.gates().len();

    let (optimized, stage2_stats): (Circuit, Stage2Stats) =
        crate::synthesize_via_commuting_groups_instrumented(circuit_after_egg);

    let telemetry = Stage2Telemetry {
        r4_removed: 0,
        group_count: stage2_stats.group_count,
        largest_group_size: stage2_stats.largest_group_size,
        cnot_count_before_synthesis: stage2_stats.cnot_count_before_synthesis,
        cnot_count_after_synthesis: stage2_stats.cnot_count_after_synthesis,
        total_time_ms: start.elapsed().as_secs_f64() * 1000.0,
        input_gate_count,
        output_gate_count: optimized.gates().len(),
    };

    (optimized, telemetry)
}

/// Capture telemetry while optimizing a circuit end-to-end (Stage 1 + Stage 2).
///
/// This wraps [`capture_stage1`] and [`capture_stage2`], merging the results
/// into a single [`OptimizationTelemetry`] with `stage2` populated. Used by
/// the backwards-compatible `/api/optimize` endpoint.
///
/// Returns `(after_egg, final, telemetry)` — both the post-Stage-1
/// intermediate and the final Stage 2 circuit, so callers can render the
/// Stage 1 card without a second request.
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
/// let (_after_egg, optimized, telemetry) = capture_telemetry(&circuit, 20);
/// println!("Optimized from {} to {} gates",
///          telemetry.input_gate_count,
///          telemetry.output_gate_count);
/// ```
pub fn capture_telemetry(
    circuit: &Circuit,
    egg_iterations: usize,
) -> (Circuit, Circuit, OptimizationTelemetry) {
    let overall_start = Instant::now();
    let input_gate_count = circuit.gates().len();

    let (after_egg, stage1_tele) = capture_stage1(circuit, egg_iterations);
    let (optimized, stage2_tele) = capture_stage2(&after_egg);

    let telemetry = OptimizationTelemetry {
        egg_saturation: stage1_tele.egg_saturation,
        total_time_ms: overall_start.elapsed().as_secs_f64() * 1000.0,
        input_gate_count,
        output_gate_count: optimized.gates().len(),
        stage2: Some(stage2_tele),
    };

    (after_egg, optimized, telemetry)
}
