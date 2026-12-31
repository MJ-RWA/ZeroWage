'use strict';

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const { buildPayrollV2Statement } = require('./payroll_v2_statement');

const salaries = [
  '3000', '4500', '2800', '5000', '3200',
  '0', '0', '0', '0', '0', '0', '0', '0', '0', '0',
  '0', '0', '0', '0', '0',
];

function runWitness(generator, wasmPath, inputPath, witnessPath) {
  return spawnSync(process.execPath, [generator, wasmPath, inputPath, witnessPath], {
    encoding: 'utf8',
  });
}

async function main() {
  const outputDir = process.argv[2];
  if (!outputDir) {
    throw new Error('Usage: node test_v2_witness.js <circom-output-directory>');
  }

  const jsDir = path.join(outputDir, 'payroll_v2_js');
  const generator = path.join(jsDir, 'generate_witness.js');
  const wasmPath = path.join(jsDir, 'payroll_v2.wasm');
  if (!fs.existsSync(generator) || !fs.existsSync(wasmPath)) {
    throw new Error('Circom witness generator or WASM file not found in: ' + jsDir);
  }

  const statement = await buildPayrollV2Statement({
    employer: 'GABC123',
    cycleId: '2026-12',
    salaries,
    minSalary: '2800',
  });

  const input = {
    salaries: statement.salaries,
    total: statement.total,
    min_salary: statement.min_salary,
    n_recipients: statement.n_recipients,
    commitment: statement.commitment,
    employer_digest: statement.employer_digest,
    cycle_digest: statement.cycle_digest,
    statement_binding: statement.statement_binding,
  };

  const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'zerowage-v2-witness-'));
  try {
    const inputPath = path.join(tempDir, 'valid-input.json');
    const witnessPath = path.join(tempDir, 'valid.wtns');
    fs.writeFileSync(inputPath, JSON.stringify(input));

    const valid = runWitness(generator, wasmPath, inputPath, witnessPath);
    if (valid.status !== 0) {
      throw new Error('Valid v2 witness generation failed:\n' + valid.stdout + '\n' + valid.stderr);
    }
    if (!fs.existsSync(witnessPath) || fs.statSync(witnessPath).size === 0) {
      throw new Error('Witness generator returned success without producing a witness');
    }

    // A salary below the public minimum must make the circuit unsatisfiable.
    const invalidInput = { ...input, min_salary: '2801' };
    const invalidInputPath = path.join(tempDir, 'invalid-input.json');
    const invalidWitnessPath = path.join(tempDir, 'invalid.wtns');
    fs.writeFileSync(invalidInputPath, JSON.stringify(invalidInput));

    const invalid = runWitness(generator, wasmPath, invalidInputPath, invalidWitnessPath);
    if (invalid.status === 0) {
      throw new Error('Circuit accepted an active salary below min_salary');
    }

    process.stdout.write('Valid v2 witness generated; below-minimum witness rejected.\n');
  } finally {
    fs.rmSync(tempDir, { recursive: true, force: true });
  }
}

main().catch((error) => {
  process.stderr.write(String(error.stack || error) + '\n');
  process.exitCode = 1;
});
