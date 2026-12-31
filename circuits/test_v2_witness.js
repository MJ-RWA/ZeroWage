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
    const validInputPath = path.join(tempDir, 'valid-input.json');
    const validWitnessPath = path.join(tempDir, 'valid.wtns');
    fs.writeFileSync(validInputPath, JSON.stringify(input));

    const valid = runWitness(generator, wasmPath, validInputPath, validWitnessPath);
    if (valid.status !== 0) {
      throw new Error('Valid v2 witness generation failed:\n' + valid.stdout + '\n' + valid.stderr);
    }
    if (!fs.existsSync(validWitnessPath) || fs.statSync(validWitnessPath).size === 0) {
      throw new Error('Witness generator returned success without producing a witness');
    }

    const invalidCases = [
      {
        name: 'under-minimum salary',
        mutate: (value) => ({ ...value, min_salary: '2801' }),
      },
      {
        name: 'incorrect total',
        mutate: (value) => ({ ...value, total: String(BigInt(value.total) + 1n) }),
      },
      {
        name: 'incorrect recipient count',
        mutate: (value) => ({ ...value, n_recipients: '4' }),
      },
      {
        name: 'tampered salary commitment',
        mutate: (value) => ({ ...value, commitment: String(BigInt(value.commitment) + 1n) }),
      },
      {
        name: 'tampered employer digest',
        mutate: (value) => ({ ...value, employer_digest: String(BigInt(value.employer_digest) + 1n) }),
      },
      {
        name: 'tampered cycle digest',
        mutate: (value) => ({ ...value, cycle_digest: String(BigInt(value.cycle_digest) + 1n) }),
      },
      {
        name: 'tampered statement binding',
        mutate: (value) => ({ ...value, statement_binding: String(BigInt(value.statement_binding) + 1n) }),
      },
      {
        name: 'nonzero inactive salary slot',
        mutate: (value) => {
          const changed = { ...value, salaries: value.salaries.slice() };
          changed.salaries[5] = '1';
          return changed;
        },
      },
    ];

    for (let index = 0; index < invalidCases.length; index++) {
      const invalidCase = invalidCases[index];
      const invalidInputPath = path.join(tempDir, 'invalid-' + index + '.json');
      const invalidWitnessPath = path.join(tempDir, 'invalid-' + index + '.wtns');
      fs.writeFileSync(invalidInputPath, JSON.stringify(invalidCase.mutate(input)));

      const result = runWitness(generator, wasmPath, invalidInputPath, invalidWitnessPath);
      if (result.status === 0) {
        throw new Error('Circuit accepted invalid case: ' + invalidCase.name);
      }
    }

    process.stdout.write(
      'Valid v2 witness generated; ' + invalidCases.length + ' adversarial witness cases rejected.\n'
    );
  } finally {
    fs.rmSync(tempDir, { recursive: true, force: true });
  }
}

main().catch((error) => {
  process.stderr.write(String(error.stack || error) + '\n');
  process.exitCode = 1;
});
