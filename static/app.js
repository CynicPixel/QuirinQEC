// Example circuits
const examples = {
    mirror: '{"cols":[["•",1,"X"],["•","X"],[1,"•","X"]]}',
    r10: '{"cols":[["•","X",1],["X","•",1],["•","X",1]]}',
    encoder: '{"cols":[[1,1,1,1,"X","•"],[1,1,1,1,"X",1,"•"],[1,1,1,1,"X",1,1,"•"],["X",1,1,1,"•"],["X",1,1,1,1,"•"],["X",1,1,1,1,1,1,"•"],["H"],["•",1,1,1,1,"X"],["•",1,1,1,1,1,"X"],["•",1,1,1,"X"],[1,"X",1,1,"•"],[1,"X",1,1,1,1,1,"•"],[1,"X",1,1,1,1,"•"],[1,"H"],[1,"•",1,1,"X"],[1,"•",1,1,1,1,1,"X"],[1,"•",1,1,1,"X"],[1,"•","X"],[1,1,"X",1,"•"],[1,1,"X",1,1,1,"•"],[1,1,"H"],[1,1,"•",1,"X"],[1,1,"•",1,1,1,"X"],[1,1,"•",1,1,1,1,"X"],[1,1,1,"X",1,"•"],[1,1,"•","X"],[1,1,1,"X","•"],[1,1,1,"H"],[1,1,1,"•",1,"X"],[1,1,1,"•",1,1,"X"],[1,1,1,"•",1,1,1,"X"]],"init":[1,1,1,1,0]}'
};

let egraphChart = null;

// Stage 1 output kept in frontend state so Stage 2 can consume it.
let stage1QuirkJson = null;
let stage2QuirkJson = null;

// Load example circuit
function loadExample(name) {
    document.getElementById('quirkInput').value = examples[name];
}

// Show/hide tabs
function showTab(tabName) {
    document.querySelectorAll('.tab-button').forEach(btn => btn.classList.remove('active'));
    document.querySelectorAll('.tab-content').forEach(content => content.classList.remove('active'));

    event.target.classList.add('active');
    document.getElementById(tabName + 'Tab').classList.add('active');
}

// Every run button funnels through renderRun() so the Optimization Results,
// Circuit Comparison, JSON export, and egg telemetry panels have a single
// update path. The textarea is the stage input — the three stages are freely
// interchangeable, and the "↻ Use as Input" button on each stage card is how
// you chain them in any order.

// Full pipeline: runs Stage 1 + Stage 2 and populates every result surface.
async function optimizeCircuit() {
    const quirkJson = document.getElementById('quirkInput').value.trim();
    const iterations = parseInt(document.getElementById('iterations').value);

    if (!quirkJson) {
        showStatus('Please enter a Quirk circuit', 'error');
        return;
    }

    showStatus('Running full pipeline...', 'loading');

    try {
        const response = await fetch('/api/optimize', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ quirk_json: quirkJson, iterations })
        });

        const data = await response.json();

        if (data.success) {
            showStatus('Full pipeline complete ✓', 'success');
            const result = data.result;

            // Stage 1 card: original → post-egg intermediate.
            if (result.stage1_output_circuit) {
                displayStage1Card(
                    result.input_circuit,
                    result.stage1_output_circuit,
                    result.telemetry && result.telemetry.total_time_ms
                );
            }

            // Stage 2 card: post-egg intermediate → final, with Stage 2 telemetry.
            if (result.stage1_output_circuit && result.telemetry && result.telemetry.stage2) {
                displayStage2Card(
                    result.stage1_output_circuit,
                    result.output_circuit,
                    result.telemetry.stage2
                );
            }

            // Opt Results + Circuit Comparison + egg telemetry: original → final.
            // Called LAST so nothing else can clobber the shared summary surfaces.
            renderRun({
                input_circuit: result.input_circuit,
                output_circuit: result.output_circuit,
                telemetry: result.telemetry,
                rawResult: result,
            });
        } else {
            showStatus('Error: ' + data.error, 'error');
        }
    } catch (error) {
        showStatus('Network error: ' + error.message, 'error');
    }
}

// Stage 1: egg equality saturation only. Runs on whatever is in the textarea.
async function runStage1() {
    const quirkJson = document.getElementById('quirkInput').value.trim();
    const iterations = parseInt(document.getElementById('iterations').value);

    if (!quirkJson) {
        showStatus('Please enter a Quirk circuit', 'error');
        return;
    }

    showStatus('Running Stage 1 (egg)...', 'loading');

    try {
        const response = await fetch('/api/optimize/stage1', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ quirk_json: quirkJson, iterations })
        });

        const data = await response.json();

        if (data.success) {
            showStatus('Stage 1 complete ✓', 'success');
            const result = data.result;

            displayStage1Card(
                result.input_circuit,
                result.output_circuit,
                result.telemetry && result.telemetry.total_time_ms
            );
            renderRun({
                input_circuit: result.input_circuit,
                output_circuit: result.output_circuit,
                telemetry: result.telemetry,
                rawResult: result,
            });
        } else {
            showStatus('Stage 1 error: ' + data.error, 'error');
        }
    } catch (error) {
        showStatus('Network error: ' + error.message, 'error');
    }
}

// Stage 2: commutation grouping + matrix synthesis. Runs on whatever is in
// the textarea — no dependency on Stage 1 having run first.
async function runStage2() {
    const quirkJson = document.getElementById('quirkInput').value.trim();
    if (!quirkJson) {
        showStatus('Please enter a Quirk circuit', 'error');
        return;
    }

    showStatus('Running Stage 2 (matrix synthesis)...', 'loading');

    try {
        const response = await fetch('/api/optimize/stage2', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ quirk_json: quirkJson })
        });

        const data = await response.json();

        if (data.success) {
            showStatus('Stage 2 complete ✓', 'success');
            const result = data.result;

            displayStage2Card(result.input_circuit, result.output_circuit, result.stage2_telemetry);
            renderRun({
                input_circuit: result.input_circuit,
                output_circuit: result.output_circuit,
                telemetry: {
                    egg_saturation: null,
                    total_time_ms: result.stage2_telemetry.total_time_ms,
                    stage2: result.stage2_telemetry,
                },
                rawResult: result,
            });
        } else {
            showStatus('Stage 2 error: ' + data.error, 'error');
        }
    } catch (error) {
        showStatus('Network error: ' + error.message, 'error');
    }
}

function copyStage1Json() {
    if (stage1QuirkJson) {
        navigator.clipboard.writeText(stage1QuirkJson);
        showStatus('Stage 1 Quirk JSON copied to clipboard', 'success');
    }
}

function copyStage2Json() {
    if (stage2QuirkJson) {
        navigator.clipboard.writeText(stage2QuirkJson);
        showStatus('Stage 2 Quirk JSON copied to clipboard', 'success');
    }
}

// Pipe a stage's output back into the input textarea so the user can run
// any stage on it next. Supports arbitrary-order chaining (including reverse
// Stage 2 → Stage 1 experiments).
function feedAsInput(source) {
    const json = source === 'stage1' ? stage1QuirkJson : stage2QuirkJson;
    if (!json) {
        showStatus(`No ${source} output available yet`, 'error');
        return;
    }
    document.getElementById('quirkInput').value = json;
    showStatus(`${source} output loaded into input — run any stage next`, 'success');
}

// Format a CNOT/H/CZ breakdown subtext for a gate_count object.
function gateBreakdown(gc) {
    const parts = [];
    if (gc.cnot) parts.push(`${gc.cnot} CNOT`);
    if (gc.h) parts.push(`${gc.h} H`);
    if (gc.cz) parts.push(`${gc.cz} CZ`);
    return parts.length ? parts.join(' + ') : '—';
}

function reductionPercent(inputTotal, outputTotal) {
    if (!inputTotal) return '0.0';
    return ((1 - outputTotal / inputTotal) * 100).toFixed(1);
}

// Stage 1 card painter — touches ONLY #stage1Card and its nested elements.
function displayStage1Card(input, output, totalTimeMs) {
    document.getElementById('stage1Card').style.display = 'block';

    document.getElementById('s1InputGates').textContent = input.gate_count.total;
    document.getElementById('s1OutputGates').textContent = output.gate_count.total;
    document.getElementById('s1InputBreakdown').textContent = gateBreakdown(input.gate_count);
    document.getElementById('s1OutputBreakdown').textContent = gateBreakdown(output.gate_count);
    document.getElementById('s1Reduction').textContent =
        reductionPercent(input.gate_count.total, output.gate_count.total) + '%';
    document.getElementById('s1Time').textContent = (totalTimeMs || 0).toFixed(2);

    if (output.quirk_url) {
        document.getElementById('s1QuirkLink').href = output.quirk_url;
    }

    stage1QuirkJson = output.quirk_json || null;
    displayCircuitInto(output.gates, 's1Circuit', output.initial_states);
}

// Stage 2 card painter — touches ONLY #stage2Card and its nested elements.
function displayStage2Card(input, output, stage2Telemetry) {
    document.getElementById('stage2Card').style.display = 'block';

    document.getElementById('s2InputGates').textContent = input.gate_count.total;
    document.getElementById('s2OutputGates').textContent = output.gate_count.total;
    document.getElementById('s2InputBreakdown').textContent = gateBreakdown(input.gate_count);
    document.getElementById('s2OutputBreakdown').textContent = gateBreakdown(output.gate_count);
    document.getElementById('s2Reduction').textContent =
        reductionPercent(input.gate_count.total, output.gate_count.total) + '%';
    document.getElementById('s2Time').textContent = (stage2Telemetry.total_time_ms || 0).toFixed(2);

    document.getElementById('s2R4').textContent = stage2Telemetry.r4_removed;
    document.getElementById('s2Groups').textContent = stage2Telemetry.group_count;
    document.getElementById('s2LargestGroup').textContent = stage2Telemetry.largest_group_size;
    document.getElementById('s2SynthDelta').textContent =
        `${stage2Telemetry.cnot_count_before_synthesis} → ${stage2Telemetry.cnot_count_after_synthesis}`;

    if (output.quirk_url) {
        document.getElementById('s2QuirkLink').href = output.quirk_url;
    }
    stage2QuirkJson = output.quirk_json || null;
    displayCircuitInto(output.gates, 's2Circuit', output.initial_states);
}

// Single update entry point for the shared summary surfaces. Every run
// handler funnels through this so Opt Results / Circuit Comparison / JSON
// tab / egg telemetry can't drift.
function renderRun({ input_circuit, output_circuit, telemetry, rawResult }) {
    const timeMs = (telemetry && typeof telemetry.total_time_ms === 'number')
        ? telemetry.total_time_ms
        : 0;
    displayResults(input_circuit, output_circuit, timeMs, rawResult);
    displayEggTelemetry(telemetry && telemetry.egg_saturation);
}

// Optimization Results + Circuit Comparison + JSON export. Pure DOM update
// keyed on its arguments — no global state reads, no side calls into other
// render functions. Call via renderRun().
function displayResults(input, output, timeMs, rawResult) {
    document.getElementById('results').classList.remove('hidden');

    document.getElementById('inputGates').textContent = input.gate_count.total;
    document.getElementById('outputGates').textContent = output.gate_count.total;
    document.getElementById('inputGatesBreakdown').textContent = gateBreakdown(input.gate_count);
    document.getElementById('outputGatesBreakdown').textContent = gateBreakdown(output.gate_count);

    document.getElementById('reduction').textContent =
        reductionPercent(input.gate_count.total, output.gate_count.total) + '%';
    const cnotDelta = input.gate_count.cnot - output.gate_count.cnot;
    document.getElementById('reductionBreakdown').textContent = `−${cnotDelta} CNOT`;
    document.getElementById('time').textContent = (timeMs || 0).toFixed(2) + 'ms';
    document.getElementById('timeBreakdown').textContent = '';

    if (input.quirk_url) {
        document.getElementById('inputQuirkLink').href = input.quirk_url;
    }
    if (output.quirk_url) {
        document.getElementById('outputQuirkLink').href = output.quirk_url;
    }

    displayCircuit(input.gates, 'inputCircuit', input.initial_states);
    displayCircuit(output.gates, 'outputCircuit', output.initial_states);

    document.getElementById('jsonOutput').textContent = JSON.stringify(rawResult, null, 2);
}

// Egg-specific panels — chart, rules table, iterations table. No-op when
// egg saturation data is absent (e.g. when Stage 2 is run alone). Leaves any
// previously rendered chart in place for context.
function displayEggTelemetry(eggSaturation) {
    if (!eggSaturation || !Array.isArray(eggSaturation.iterations)) {
        return;
    }
    displayEGraphChart(eggSaturation.iterations);
    displayRulesTable(eggSaturation.rule_summary);
    displayIterationsTable(eggSaturation.iterations);
}

// Display circuit gates with initial states
function displayCircuit(gates, elementId, initialStates) {
    displayCircuitInto(gates, elementId, initialStates);
}

function displayCircuitInto(gates, elementId, initialStates) {
    const el = document.getElementById(elementId);

    let text = '';

    // Show initial states if any
    if (initialStates && Object.keys(initialStates).length > 0) {
        text += '// Initial States:\n';
        for (const [qubit, state] of Object.entries(initialStates)) {
            text += `//   q${qubit}: |${state}⟩\n`;
        }
        text += '\n';
    }

    if (gates.length === 0) {
        text += '(no gates)';
        el.textContent = text;
        return;
    }

    gates.forEach((gate, i) => {
        if (gate.type === 'CNOT') {
            text += `${i}: CNOT(q${gate.control}, q${gate.target})\n`;
        } else if (gate.type === 'H') {
            text += `${i}: H(q${gate.qubit})\n`;
        } else if (gate.type === 'CZ') {
            text += `${i}: CZ(q${gate.qubit_a}, q${gate.qubit_b})\n`;
        }
    });
    el.textContent = text;
}

// Display e-graph growth chart
function displayEGraphChart(iterations) {
    const ctx = document.getElementById('egraphChart').getContext('2d');

    if (egraphChart) {
        egraphChart.destroy();
    }

    egraphChart = new Chart(ctx, {
        type: 'line',
        data: {
            labels: iterations.map(i => i.iteration),
            datasets: [
                {
                    label: 'E-Classes',
                    data: iterations.map(i => i.egraph_classes),
                    borderColor: '#6366f1',
                    backgroundColor: 'rgba(99, 102, 241, 0.1)',
                    tension: 0.3
                },
                {
                    label: 'E-Nodes',
                    data: iterations.map(i => i.egraph_nodes),
                    borderColor: '#8b5cf6',
                    backgroundColor: 'rgba(139, 92, 246, 0.1)',
                    tension: 0.3
                }
            ]
        },
        options: {
            responsive: true,
            maintainAspectRatio: true,
            plugins: {
                legend: {
                    labels: { color: '#f1f5f9' }
                }
            },
            scales: {
                x: {
                    grid: { color: '#334155' },
                    ticks: { color: '#94a3b8' }
                },
                y: {
                    grid: { color: '#334155' },
                    ticks: { color: '#94a3b8' }
                }
            }
        }
    });
}

// Display rules table
function displayRulesTable(ruleSummary) {
    const el = document.getElementById('rulesTable');

    if (ruleSummary.effectiveness_rank.length === 0) {
        el.innerHTML = '<p>No rules applied</p>';
        return;
    }

    let html = '<table><thead><tr><th>Rank</th><th>Rule</th><th>Applications</th></tr></thead><tbody>';

    ruleSummary.effectiveness_rank.slice(0, 10).forEach((item, i) => {
        html += `<tr><td>${i + 1}</td><td>${item[0]}</td><td>${item[1]}</td></tr>`;
    });

    html += '</tbody></table>';
    el.innerHTML = html;
}

// Display iterations table
function displayIterationsTable(iterations) {
    const el = document.getElementById('iterationsTable');

    let html = '<table><thead><tr><th>Iter</th><th>Classes</th><th>Nodes</th><th>Rules Applied</th><th>Time (ms)</th></tr></thead><tbody>';

    iterations.forEach(iter => {
        const totalRules = Object.values(iter.rules_applied).reduce((a, b) => a + b, 0);
        html += `<tr>
            <td>${iter.iteration}</td>
            <td>${iter.egraph_classes}</td>
            <td>${iter.egraph_nodes}</td>
            <td>${totalRules}</td>
            <td>${iter.time_ms.toFixed(2)}</td>
        </tr>`;
    });

    html += '</tbody></table>';
    el.innerHTML = html;
}

// Show status message
function showStatus(message, type) {
    const el = document.getElementById('status');
    el.textContent = message;
    el.className = 'status ' + type;
}

// Load R6 mirror example on page load
window.addEventListener('load', () => {
    loadExample('mirror');
});
