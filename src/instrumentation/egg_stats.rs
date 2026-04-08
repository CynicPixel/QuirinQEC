//! Extract statistics from egg Runner
//!
//! This module provides comprehensive telemetry extraction from the egg library's
//! equality saturation results.

use std::collections::HashMap;
use serde::{Serialize, Deserialize};
use egg::Runner;
use crate::rewrite::QuantumCircuit;

/// Statistics from a single iteration of equality saturation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IterationStats {
    pub iteration: usize,
    pub egraph_nodes: usize,
    pub egraph_classes: usize,
    pub rules_applied: HashMap<String, usize>,
    pub time_ms: f64,
}

/// Summary of e-graph size at a point in time
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EGraphSize {
    pub num_classes: usize,
    pub num_nodes: usize,
}

/// Aggregated rule application statistics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleSummary {
    /// Total applications per rule across all iterations
    pub total_applications: HashMap<String, usize>,
    /// Rules sorted by application count (descending)
    pub effectiveness_rank: Vec<(String, usize)>,
}

/// Complete statistics from egg equality saturation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EggSaturationStats {
    pub iterations: Vec<IterationStats>,
    pub stop_reason: String,
    pub final_egraph_size: EGraphSize,
    pub rule_summary: RuleSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alternative_extractions: Option<Vec<crate::instrumentation::ExtractionResult>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub egraph_structure: Option<crate::instrumentation::EGraphStructure>,
}

/// Extract comprehensive statistics from an egg Runner
pub fn extract_egg_stats(runner: &Runner<QuantumCircuit, ()>) -> EggSaturationStats {
    extract_egg_stats_full(runner, false, false)
}

/// Extract comprehensive statistics with optional advanced features
pub fn extract_egg_stats_full(
    runner: &Runner<QuantumCircuit, ()>,
    include_multi_extraction: bool,
    include_egraph_structure: bool,
) -> EggSaturationStats {
    let mut iterations = Vec::new();

    for (i, iter) in runner.iterations.iter().enumerate() {
        let rules_applied: HashMap<String, usize> = iter
            .applied
            .iter()
            .map(|(name, &count)| (name.to_string(), count))
            .collect();

        iterations.push(IterationStats {
            iteration: i,
            egraph_nodes: iter.egraph_nodes,
            egraph_classes: iter.egraph_classes,
            rules_applied,
            time_ms: iter.total_time * 1000.0, // Convert to milliseconds
        });
    }

    let final_egraph_size = EGraphSize {
        num_classes: runner.egraph.number_of_classes(),
        num_nodes: runner.egraph.total_number_of_nodes(),
    };

    let stop_reason = format!("{:?}", runner.stop_reason);

    let rule_summary = compute_rule_summary(&iterations);

    // Optional: multi-extraction analysis
    let alternative_extractions = if include_multi_extraction {
        // We'd need root ID - skip for now, will add in enhanced version
        None
    } else {
        None
    };

    // Optional: e-graph structure analysis
    let egraph_structure = if include_egraph_structure {
        Some(crate::instrumentation::analyze_egraph(&runner.egraph, 20))
    } else {
        None
    };

    EggSaturationStats {
        iterations,
        stop_reason,
        final_egraph_size,
        rule_summary,
        alternative_extractions,
        egraph_structure,
    }
}

/// Compute aggregated rule statistics
fn compute_rule_summary(iterations: &[IterationStats]) -> RuleSummary {
    let mut total_applications: HashMap<String, usize> = HashMap::new();

    for iter in iterations {
        for (rule, &count) in &iter.rules_applied {
            *total_applications.entry(rule.clone()).or_insert(0) += count;
        }
    }

    let mut effectiveness_rank: Vec<(String, usize)> = total_applications
        .iter()
        .map(|(rule, &count)| (rule.clone(), count))
        .collect();

    effectiveness_rank.sort_by(|a, b| b.1.cmp(&a.1)); // Descending by count

    RuleSummary {
        total_applications,
        effectiveness_rank,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rule_summary_sorting() {
        let iterations = vec![
            IterationStats {
                iteration: 0,
                egraph_nodes: 10,
                egraph_classes: 5,
                rules_applied: [
                    ("rule_a".to_string(), 5),
                    ("rule_b".to_string(), 2),
                ]
                .iter()
                .cloned()
                .collect(),
                time_ms: 1.0,
            },
            IterationStats {
                iteration: 1,
                egraph_nodes: 15,
                egraph_classes: 7,
                rules_applied: [
                    ("rule_a".to_string(), 3),
                    ("rule_c".to_string(), 10),
                ]
                .iter()
                .cloned()
                .collect(),
                time_ms: 2.0,
            },
        ];

        let summary = compute_rule_summary(&iterations);

        assert_eq!(summary.total_applications["rule_a"], 8);
        assert_eq!(summary.total_applications["rule_b"], 2);
        assert_eq!(summary.total_applications["rule_c"], 10);

        // Should be sorted descending
        assert_eq!(summary.effectiveness_rank[0].0, "rule_c");
        assert_eq!(summary.effectiveness_rank[0].1, 10);
    }
}
