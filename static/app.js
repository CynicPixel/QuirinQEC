// Example circuits
const examples = {
    mirror: '{"cols":[["•",1,"X"],["•","X"],[1,"•","X"]]}',
    r10: '{"cols":[["•","X",1],["X","•",1],["•","X",1]]}'
};

let egraphChart = null;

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

// Optimize circuit
async function optimizeCircuit() {
    const quirkJson = document.getElementById('quirkInput').value.trim();
    const iterations = parseInt(document.getElementById('iterations').value);
    const statusEl = document.getElementById('status');

    if (!quirkJson) {
        showStatus('Please enter a Quirk circuit', 'error');
        return;
    }

    showStatus('Optimizing circuit...', 'loading');

    try {
        const response = await fetch('/api/optimize', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ quirk_json: quirkJson, iterations })
        });

        const data = await response.json();

        if (data.success) {
            showStatus('Optimization complete! ✓', 'success');
            displayResults(data.result);
        } else {
            showStatus('Error: ' + data.error, 'error');
        }
    } catch (error) {
        showStatus('Network error: ' + error.message, 'error');
    }
}

// Display optimization results
function displayResults(result) {
    document.getElementById('results').classList.remove('hidden');

    // Stats
    const input = result.input_circuit;
    const output = result.output_circuit;
    const telemetry = result.telemetry;

    document.getElementById('inputGates').textContent = input.gate_count.total;
    document.getElementById('outputGates').textContent = output.gate_count.total;

    const reduction = ((1 - output.gate_count.total / input.gate_count.total) * 100).toFixed(1);
    document.getElementById('reduction').textContent = reduction + '%';
    document.getElementById('time').textContent = telemetry.total_time_ms.toFixed(2) + 'ms';

    // Quirk links
    if (input.quirk_url) {
        document.getElementById('inputQuirkLink').href = input.quirk_url;
    }
    if (output.quirk_url) {
        document.getElementById('outputQuirkLink').href = output.quirk_url;
    }

    // Circuit displays
    displayCircuit(input.gates, 'inputCircuit', input.initial_states);
    displayCircuit(output.gates, 'outputCircuit', output.initial_states);

    // E-graph chart
    displayEGraphChart(telemetry.egg_saturation.iterations);

    // Rules table
    displayRulesTable(telemetry.egg_saturation.rule_summary);

    // Iterations table
    displayIterationsTable(telemetry.egg_saturation.iterations);

    // JSON output
    document.getElementById('jsonOutput').textContent = JSON.stringify(result, null, 2);
}

// Display circuit gates with initial states
function displayCircuit(gates, elementId, initialStates) {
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
