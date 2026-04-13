```
 ██████╗ ██╗   ██╗██╗██████╗ ██╗███╗   ██╗
██╔═══██╗██║   ██║██║██╔══██╗██║████╗  ██║
██║   ██║██║   ██║██║██████╔╝██║██╔██╗ ██║
██║▄▄ ██║██║   ██║██║██╔══██╗██║██║╚██╗██║
╚██████╔╝╚██████╔╝██║██║  ██║██║██║ ╚████║
 ╚══▀▀═╝  ╚═════╝ ╚═╝╚═╝  ╚═╝╚═╝╚═╝  ╚═══╝

 A fast QEC Code Optimization toolchain
```

A Rust-based quantum circuit optimizer that minimizes CNOT and Hadamard gate counts using **equality saturation** ([egg](https://docs.rs/egg)) and **GF(2) matrix synthesis**. Implements the two-stage pipeline from *"Optimization of Quantum Circuits for Stabilizer Codes"* (Mondal & Parhi, 2024).

---

## Table of Contents

- [Overview](#overview)
- [Installation](#installation)
- [Quick Start](#quick-start)
- [Project Structure](#project-structure)
- [Architecture](#architecture)
  - [Two-Stage Pipeline](#two-stage-pipeline)
  - [Circuit Module](#1-circuit-module-srccircuitmodrs)
  - [Rewrite Module](#2-rewrite-module-srcrewritemodrs)
  - [Matrix Module](#3-matrix-module-srcmatrixmodrs)
- [Usage](#usage)
  - [Basic Optimization](#basic-optimization)
  - [Full Pipeline](#full-pipeline-optimizecircuit)
  - [Direct GF(2) Synthesis](#direct-gf2-matrix-synthesis)
  - [State-Dependent Rules](#state-dependent-optimization-r4r5)
  - [Custom Circuits](#running-on-custom-inputs)
- [Rewrite Rules](#rewrite-rules)
- [Testing](#testing)
- [Extending the Codebase](#extending-the-codebase)
- [Debugging & Troubleshooting](#debugging--troubleshooting)
- [References](#references)

---

## Overview

Quirin optimizes CNOT+H quantum circuits in two stages:

1. **Equality saturation** (global): Applies CNOT rewrite rules (mirror, commutation, self-cancellation, H cancellation, CNOT reversal) via an e-graph, exploring all equivalent circuits simultaneously — no path-dependency issues.
2. **GF(2) matrix synthesis** (per CNOT island): Encodes each maximal CNOT-only subcircuit as an n×n binary matrix, reduces it via a greedy heuristic with Gaussian elimination fallback, and synthesizes a shorter CNOT sequence.

### Key Features

- **Path-independent optimization**: egg explores ALL rewrite orders simultaneously
- **Guaranteed equivalence**: GF(2) matrix verification after every synthesis step
- **Modular design**: Circuit, Rewrite, and Matrix modules are independently testable
- **State-dependent rules**: Removes provably redundant gates when initial qubit states are known (R4: control |0⟩, R5: target |+⟩)

---

## Installation

### Prerequisites

- **Rust 1.70+** — install from [rustup.rs](https://rustup.rs)

```bash
# Windows
winget install Rustlang.Rust.MSVC
# or
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### Build & Test

```bash
cd quirin

# Build (downloads egg, indexmap automatically)
cargo build --release

# Run all 30 tests
cargo test

# Run examples
cargo run --example optimize
```

---

## Quick Start

```rust
use quirin::*;

fn main() {
    // Build a circuit with a CNOT mirror pattern
    let mut circuit = Circuit::new(3);
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::CNOT(1, 2));
    circuit.add_gate(Gate::CNOT(0, 1)); // Mirror: 3→2 CNOTs

    // Run the full two-stage pipeline
    let optimized = optimize_circuit(&circuit, 15);

    println!("Before: {}", circuit.count_gates());  // 3 CNOTs
    println!("After:  {}", optimized.count_gates()); // 2 CNOTs

    // Verify equivalence as unitaries (up to global phase)
    assert!(verify_circuit_equivalence(&circuit, &optimized));
}
```

---

## Project Structure

```
quirin/
├── Cargo.toml                 # Dependencies: egg 0.9, indexmap 2.0
├── README.md                  # This file
├── CNOT_Rewrite_Set.txt       # Reference: full rewrite rule catalogue
│
├── src/
│   ├── lib.rs                 # Public API: optimize_circuit(), verify_circuit_equivalence()
│   ├── tests.rs               # 30 integration tests (pipeline, equivalence, edge cases)
│   │
│   ├── circuit/
│   │   └── mod.rs             # Gate enum (CNOT, H, CZ), Circuit struct, cnot_islands()
│   │
│   ├── rewrite/
│   │   └── mod.rs             # egg language, CnotCost, make_cnot_rules(), optimize_with_egg()
│   │
│   └── matrix/
│       ├── mod.rs             # GF2Matrix, cnot_sequence_to_matrix(), matrix_synthesis()
│       ├── greedy.rs          # greedy_reduction() — heuristic row-op minimization
│       ├── gaussian.rs        # gaussian_elimination() — guaranteed GF(2) fallback
│       └── benchmark.rs       # compare_strategies(), ReductionStats
│
└── examples/
    ├── optimize.rs            # 5 worked examples (mirror, H cancel, synthesis, pipeline, R4)
    └── eight_qubit_encoder.rs # [[8,3,3]] stabilizer code encoder
```

---

## Architecture

### Two-Stage Pipeline

```
Input Circuit (CNOT + H gates)
         │
         ▼
┌──────────────────────────────────────┐
│  STAGE 1: Equality Saturation        │
│  (rewrite module — egg e-graph)      │
│                                      │
│  • Convert circuit → binary seq tree │
│  • Apply all rewrite rules           │
│  • Saturate (explore equivalences)   │
│  • Extract minimum-cost circuit      │
│  • Verify GF(2) equivalence          │
└──────────┬───────────────────────────┘
           │
           ▼
┌──────────────────────────────────────┐
│  Identify CNOT Islands               │
│  cnot_islands() → [(start, end),...] │
└──────────┬───────────────────────────┘
           │
           ▼
┌──────────────────────────────────────┐
│  STAGE 2: GF(2) Matrix Synthesis     │
│  (matrix module — per island)        │
│                                      │
│  For each CNOT island:               │
│    CNOTs → GF(2) matrix              │
│    → greedy reduction + Gaussian     │
│    → backtrack → optimized CNOTs     │
└──────────┬───────────────────────────┘
           │
           ▼
      Optimized Circuit
```

The entry point `optimize_circuit(&circuit, egg_iterations)` runs both stages and reassembles the final circuit.

---

### 1. Circuit Module (`src/circuit/mod.rs`)

Core data structures for quantum circuit representation.

| Type | Description |
|------|-------------|
| `Gate::CNOT(ctrl, targ)` | Controlled-NOT gate (order matters) |
| `Gate::H(qubit)` | Hadamard gate |
| `Gate::CZ(a, b)` | Controlled-Z (symmetric: `CZ(0,1) == CZ(1,0)`) |
| `Circuit` | Ordered sequence of gates with qubit count and initial states |
| `QubitState` | `Zero`, `One`, `Plus`, `Minus`, `Unknown` |
| `Qubit` | Type alias for `usize` (0-indexed) |

**Key methods**:

| Method | Description |
|--------|-------------|
| `Circuit::new(n)` | Create n-qubit circuit (default states: Unknown) |
| `add_gate(gate)` | Append gate (validates qubit indices) |
| `count_gates()` | Returns `GateCount { cnot, h, cz }` |
| `depth()` | Circuit depth (parallelism-aware) |
| `cnot_islands()` | Maximal CNOT-only subcircuit ranges `[(start, end), ...]` |
| `set_initial_state(q, state)` | Set known qubit state for R4/R5 rules |

---

### 2. Rewrite Module (`src/rewrite/mod.rs`)

Equality saturation engine using [egg](https://docs.rs/egg).

**E-graph language** (binary `Seq` for pattern matching via associativity):

```
QuantumCircuit ::= cnot(qubit, qubit)
                 | h(qubit)
                 | seq(expr, expr)      ← binary composition
                 | id                    ← identity (no-op)
                 | <integer>             ← qubit index
```

**Cost function** (`CnotCost`): CNOT = 100, H = 1. The nonzero H cost ensures the extractor prefers cancelling H pairs over keeping them.

**Key functions**:

| Function | Description |
|----------|-------------|
| `make_cnot_rules()` | Returns the conservative rewrite rule set |
| `optimize_with_egg(&circuit, iters)` | Run saturation + extract best circuit |
| `apply_state_dependent_rules(&mut circuit)` | Post-pass: apply R4/R5 with state propagation |
| `circuit_to_expr(&circuit)` | Convert to egg `RecExpr` (right-associated binary tree) |
| `expr_to_circuit(&expr, n)` | Convert egg expression back to `Circuit` |

---

### 3. Matrix Module (`src/matrix/mod.rs`)

GF(2) linear algebra for CNOT-only optimization.

**Core insight**: A CNOT circuit on n qubits corresponds to an n×n invertible matrix over GF(2). Each `CNOT(ctrl, targ)` is a row operation `R_targ ← R_targ ⊕ R_ctrl`.

| Type/Function | Description |
|---------------|-------------|
| `GF2Matrix` | n×n binary matrix with XOR row operations |
| `RowOp { dst, src }` | Row operation → `CNOT(src, dst)` |
| `cnot_sequence_to_matrix(gates, n)` | Compile CNOTs into GF(2) matrix |
| `matrix_synthesis(target, n)` | Synthesize optimal-ish CNOT sequence from matrix |
| `optimize_cnot_subcircuit(gates, n)` | End-to-end: compile → reduce → synthesize |
| `greedy_reduction(matrix)` | Heuristic: prefer ops removing ≥2 ones |
| `gaussian_elimination(matrix)` | Guaranteed fallback (O(n³)) |

**⚠️ Important**: These are n×n **Boolean linear maps** over GF(2), *not* 2ⁿ×2ⁿ quantum unitary matrices. They track computational basis bit flow through CNOT-only circuits.

---

## Usage

### Basic Optimization

```rust
use quirin::*;

let mut circuit = Circuit::new(3);
circuit.add_gate(Gate::H(0));
circuit.add_gate(Gate::H(0));       // H·H = I → cancelled
circuit.add_gate(Gate::CNOT(0, 1));
circuit.add_gate(Gate::CNOT(1, 2));
circuit.add_gate(Gate::CNOT(0, 1)); // Mirror pattern → 3→2

let optimized = optimize_circuit(&circuit, 15);
// Result: 2 CNOTs (H pair cancelled, mirror reduced)
```

### Full Pipeline (`optimize_circuit`)

```rust
use quirin::*;

let mut circuit = Circuit::new(5);
circuit.add_gate(Gate::H(0));
circuit.add_gate(Gate::CNOT(0, 1));
circuit.add_gate(Gate::CNOT(1, 2));
circuit.add_gate(Gate::CNOT(0, 1));
circuit.add_gate(Gate::H(1));
circuit.add_gate(Gate::CNOT(2, 3));
circuit.add_gate(Gate::CNOT(3, 4));

// Runs egg rewriting + GF(2) synthesis on each CNOT island
let optimized = optimize_circuit(&circuit, 15);
println!("Result: {}", optimized.count_gates());
```

### Direct GF(2) Matrix Synthesis

```rust
use quirin::*;

let gates = vec![
    Gate::CNOT(0, 1),
    Gate::CNOT(1, 2),
    Gate::CNOT(2, 3),
    Gate::CNOT(0, 2),
    Gate::CNOT(1, 3),
];

// Optimize a CNOT-only island directly
let optimized = matrix::optimize_cnot_subcircuit(&gates, 4);

// Verify equivalence
let m1 = cnot_sequence_to_matrix(&gates, 4);
let m2 = cnot_sequence_to_matrix(&optimized, 4);
assert_eq!(m1, m2);
```

### State-Dependent Optimization (R4/R5)

```rust
use quirin::*;

let mut circuit = Circuit::new(3);
circuit.set_initial_state(0, QubitState::Zero);  // qubit 0 starts in |0⟩
circuit.add_gate(Gate::CNOT(0, 1));  // Control is |0⟩ → removed by R4
circuit.add_gate(Gate::CNOT(1, 2));  // Stays — control state unknown

let optimized = optimize_circuit(&circuit, 10);
// CNOT(0,1) removed; 2→1 CNOTs
```

### Running on Custom Inputs

To optimize your own circuit, create a Rust program that uses Quirin as a library:

**1. Add to an existing project:**
```toml
# In your Cargo.toml
[dependencies]
quirin = { path = "/path/to/quirin" }
```

**2. Or create a new file in `examples/`:**

```rust
// examples/my_circuit.rs
use quirin::*;

fn main() {
    let n = 6;  // number of qubits
    let mut circuit = Circuit::new(n);

    // Build your circuit gate by gate
    circuit.add_gate(Gate::H(0));
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::CNOT(0, 2));
    circuit.add_gate(Gate::H(0));
    circuit.add_gate(Gate::CNOT(1, 3));
    circuit.add_gate(Gate::CNOT(2, 4));
    circuit.add_gate(Gate::CNOT(3, 5));
    // ... add more gates

    // Optionally set known initial states for R4/R5
    // circuit.set_initial_state(0, QubitState::Zero);

    // Run the full pipeline (egg rewriting + GF(2) synthesis)
    let optimized = optimize_circuit(&circuit, 15);

    println!("Original: {}", circuit.count_gates());
    println!("Optimized: {}", optimized.count_gates());
    println!("Depth: {} → {}", circuit.depth(), optimized.depth());

    // Print gate-by-gate
    println!("\nOptimized circuit:");
    println!("{}", optimized);
}
```

**3. Run it:**
```bash
cargo run --example my_circuit
```

---

## Rewrite Rules

The equality saturation engine applies the following conservative rule set (no expansion rules):

| Rule | Pattern | Result | Notes |
|------|---------|--------|-------|
| **R6: Mirror** | `CX(a,b) CX(b,c) CX(a,b)` | `CX(b,c) CX(a,c)` | 3→2, most impactful |
| **R7: Reversal** | `H(a) H(b) CX(a,b) H(a) H(b)` | `CX(b,a)` | 5→1, swaps direction |
| **R9: Commutation** | `CX(a,c) CX(b,c)` | `CX(b,c) CX(a,c)` | Same target commute |
| **R9: Commutation** | `CX(a,b) CX(a,c)` | `CX(a,c) CX(a,b)` | Same control commute |
| **Self-cancel** | `CX(a,b) CX(a,b)` | Identity | CNOT is self-inverse |
| **H cancel** | `H(a) H(a)` | Identity | Hadamard is self-inverse |
| **Associativity** | `seq(seq(a,b), c)` | `seq(a, seq(b,c))` | Enables pattern matching |
| **Identity elim** | `seq(id, x)` / `seq(x, id)` | `x` | Clean up after cancellations |

State-dependent rules (applied as a post-pass with state propagation):

| Rule | Condition | Effect |
|------|-----------|--------|
| **R4** | Control qubit is \|0⟩ | CNOT removed (no-op) |
| **R5** | Target qubit is \|+⟩ | CNOT removed (no-op) |

---

## Testing

```bash
# Run all 30 tests
cargo test

# Run with visible output
cargo test -- --nocapture

# Run a specific test
cargo test test_cnot_mirror
cargo test test_multi_island_pipeline
cargo test test_state_dependent_r4

# Run only integration tests
cargo test --lib
```

The test suite covers:
- Basic rewrite patterns (mirror, H cancel, self-cancel)
- Multi-island pipeline with interleaved H gates
- State-dependent R4/R5 with state propagation
- GF(2) matrix synthesis equivalence
- Edge cases (empty circuit, single gate, H-only circuit)
- Semantics preservation across the full pipeline

---

## Extending the Codebase

### Adding New Rewrite Rules

```rust
// In src/rewrite/mod.rs, inside make_cnot_rules():
rw!("my-rule-name";
    "(pattern using ?a ?b ?c)" => "(replacement)")
```

Test with a specific circuit in `src/tests.rs`, then tune `egg_iterations` if needed.

### Adding New Gate Types

1. Add variant to `Gate` enum in `src/circuit/mod.rs`
2. Add node to `define_language!` macro in `src/rewrite/mod.rs`
3. Update `circuit_to_expr()` and `expr_to_circuit()` conversion functions
4. Define rewrite rules in `make_cnot_rules()`
5. Update `CnotCost` if the gate should contribute to cost

### Custom Cost Functions

```rust
struct DepthCost;
impl CostFunction<QuantumCircuit> for DepthCost {
    type Cost = usize;
    fn cost<C>(&mut self, enode: &QuantumCircuit, mut costs: C) -> Self::Cost
    where C: FnMut(Id) -> Self::Cost {
        // Your cost logic here
    }
}
```

---

## Debugging & Troubleshooting

### Print E-graph Statistics

The `optimize_with_egg()` function prints iteration count, e-graph size, and best cost automatically.

### Verify Circuit Equivalence

Whole-circuit unitary equivalence (spans H barriers, up to global phase):

```rust
assert!(verify_circuit_equivalence(&original, &optimized));
```

GF(2) matrix check (faster, but only valid for CNOT-only subsequences):

```rust
let m1 = cnot_sequence_to_matrix(&original_gates, n);
let m2 = cnot_sequence_to_matrix(&optimized_gates, n);
assert_eq!(m1, m2, "Circuits differ!");
```

### E-graph Too Large / Slow

Reduce `egg_iterations` (10 is usually enough for simple patterns, 15-20 for complex ones). The node limit is set to 100k by default.

### No Optimization Happening

- Increase iterations to 15-20
- Check that the circuit actually contains optimizable patterns
- Use `cargo test -- --nocapture` to see egg's internal stats

### Build Issues

```bash
cargo clean
cargo build
rustup update stable  # ensure latest Rust
```

---

## References

1. Mondal, A., & Parhi, K. K. (2024). "Optimization of Quantum Circuits for Stabilizer Codes." *IEEE Transactions on Circuits and Systems*.

2. Willsey, M., et al. (2021). "egg: Fast and extensible equality saturation." *POPL 2021*.

3. Patel, K. N., Markov, I. L., & Hayes, J. P. (2008). "Optimal synthesis of linear reversible circuits." *Quantum Information & Computation*.

---

## License

MIT License — see LICENSE file for details.

**Note**: This is research software. Always verify that optimized circuits preserve correct semantics via GF(2) matrix equivalence checks.
