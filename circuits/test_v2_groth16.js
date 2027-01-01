'use strict';

const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const { buildPayrollV2Statement } = require('./payroll_v2_statement');

const BASE_FIELD =
  21888242871839275222246405745257275088696311157297823662689037894645226208583n;
const SCALAR_FIELD =
  21888242871839275222246405745257275088548364400416034343698204186575808495617n;

const salaries = [
  '3000', '4500', '2800', '5000', '3200',
  '0', '0', '0', '0', '0', '0', '0', '0', '0', '0',
  '0', '0', '0', '0', '0',
];

function runCli(args) {
  const cli = path.join(__dirname, 'node_modules', '.bin', 'snarkjs');
  const result = spawnSync(cli, args, { encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 });
  if (result.error || result.status !== 0) {
    throw new Error(
      'snarkjs ' + args.join(' ') + ' failed:\n' +
      (result.stdout || '') + '\n' + (result.stderr || '') +
      (result.error ? '\n' + result.error.message : '')
    );
  }
  return result.stdout || '';
}

function fieldElement(value, modulus, label) {
  const integer = BigInt(value);
  if (integer < 0n || integer >= modulus) {
    throw new Error(label + ' is outside its canonical field range');
  }
  return integer.toString(16).padStart(64, '0');
}

function g1Bytes(point, label) {
  if (!Array.isArray(point) || point.length !== 3 || BigInt(point[2]) !== 1n) {
    throw new Error(label + ' must be an affine G1 point with z=1');
  }
  return (
    fieldElement(point[0], BASE_FIELD, label + '.x') +
    fieldElement(point[1], BASE_FIELD, label + '.y')
  );
}

function g2Bytes(point, label) {
  if (
    !Array.isArray(point) || point.length !== 3 ||
    !Array.isArray(point[0]) || !Array.isArray(point[1]) ||
    !Array.isArray(point[2]) || point[0].length !== 2 ||
    point[1].length !== 2 || BigInt(point[2][0]) !== 1n ||
    BigInt(point[2][1]) !== 0n
  ) {
    throw new Error(label + ' must be an affine G2 point with z=(1,0)');
  }

  // Soroban encodes each Fq2 coordinate as c1 || c0 (big-endian).
  return (
    fieldElement(point[0][1], BASE_FIELD, label + '.x.c1') +
    fieldElement(point[0][0], BASE_FIELD, label + '.x.c0') +
    fieldElement(point[1][1], BASE_FIELD, label + '.y.c1') +
    fieldElement(point[1][0], BASE_FIELD, label + '.y.c0')
  );
}

function serializePublicSignals(signals) {
  if (!Array.isArray(signals) || signals.length !== 7) {
    throw new Error('Expected exactly seven public signals');
  }
  return (
    signals.length.toString(16).padStart(8, '0') +
    signals.map((value, index) => fieldElement(value, SCALAR_FIELD, 'public signal ' + index)).join('')
  );
}

function serializeProof(proof) {
  return g1Bytes(proof.pi_a, 'proof.pi_a') +
    g2Bytes(proof.pi_b, 'proof.pi_b') +
    g1Bytes(proof.pi_c, 'proof.pi_c');
}

function serializeVerificationKey(vk) {
  if (!Array.isArray(vk.IC) || vk.IC.length !== 8 || vk.nPublic !== 7) {
    throw new Error('Verification key must contain eight IC points for seven public signals');
  }
  return (
    g1Bytes(vk.vk_alpha_1, 'vk.alpha') +
    g2Bytes(vk.vk_beta_2, 'vk.beta') +
    g2Bytes(vk.vk_gamma_2, 'vk.gamma') +
    g2Bytes(vk.vk_delta_2, 'vk.delta') +
    vk.IC.length.toString(16).padStart(8, '0') +
    vk.IC.map((point, index) => g1Bytes(point, 'vk.IC[' + index + ']')).join('')
  );
}

async function main() {
  const outputDir = process.argv[2];
  const fixtureDir = process.argv[3];
  if (!outputDir || !fixtureDir) {
    throw new Error('Usage: node test_v2_groth16.js <circom-output-directory> <fixture-output-directory>');
  }

  const jsDir = path.join(outputDir, 'payroll_v2_js');
  const r1csPath = path.join(outputDir, 'payroll_v2.r1cs');
  const wasmPath = path.join(jsDir, 'payroll_v2.wasm');
  const witnessGenerator = path.join(jsDir, 'generate_witness.js');
  for (const required of [r1csPath, wasmPath, witnessGenerator]) {
    if (!fs.existsSync(required)) throw new Error('Missing circuit build output: ' + required);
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

  const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'zerowage-v2-groth16-'));
  try {
    const inputPath = path.join(tempDir, 'input.json');
    const witnessPath = path.join(tempDir, 'witness.wtns');
    const pot0 = path.join(tempDir, 'pot15_0000.ptau');
    const pot1 = path.join(tempDir, 'pot15_0001.ptau');
    const potFinal = path.join(tempDir, 'pot15_final.ptau');
    const initialZkey = path.join(tempDir, 'circuit_0000.zkey');
    const finalZkey = path.join(tempDir, 'circuit_final.zkey');
    const vkPath = path.join(tempDir, 'verification_key.json');
    const proofPath = path.join(tempDir, 'proof.json');
    const publicPath = path.join(tempDir, 'public.json');

    fs.writeFileSync(inputPath, JSON.stringify(input));
    const witness = spawnSync(process.execPath, [witnessGenerator, wasmPath, inputPath, witnessPath], {
      encoding: 'utf8',
      maxBuffer: 16 * 1024 * 1024,
    });
    if (witness.error || witness.status !== 0 || !fs.existsSync(witnessPath)) {
      throw new Error('Could not generate v2 witness:\n' + (witness.stdout || '') + '\n' + (witness.stderr || ''));
    }

    // This ephemeral, single-run setup is only a CI interoperability smoke test.
    // Its proving and verification keys must never be used for production payrolls.
    runCli(['powersoftau', 'new', 'bn128', '15', pot0, '-v']);
    runCli([
      'powersoftau', 'contribute', pot0, pot1,
      '--name=ZeroWage CI-only contribution',
      '-e=' + crypto.randomBytes(32).toString('hex'),
    ]);
    runCli(['powersoftau', 'prepare', 'phase2', pot1, potFinal, '-v']);
    runCli(['groth16', 'setup', r1csPath, potFinal, initialZkey]);
    runCli([
      'zkey', 'contribute', initialZkey, finalZkey,
      '--name=ZeroWage CI-only zkey contribution',
      '-e=' + crypto.randomBytes(32).toString('hex'),
    ]);
    runCli(['zkey', 'verify', r1csPath, potFinal, finalZkey]);
    runCli(['zkey', 'export', 'verificationkey', finalZkey, vkPath]);
    runCli(['groth16', 'prove', finalZkey, witnessPath, proofPath, publicPath]);
    runCli(['groth16', 'verify', vkPath, publicPath, proofPath]);

    const proof = JSON.parse(fs.readFileSync(proofPath, 'utf8'));
    const publicSignals = JSON.parse(fs.readFileSync(publicPath, 'utf8'));
    const vk = JSON.parse(fs.readFileSync(vkPath, 'utf8'));
    if (publicSignals.length !== statement.publicSignals.length ||
        publicSignals.some((value, index) => BigInt(value) !== BigInt(statement.publicSignals[index]))) {
      throw new Error('Groth16 public signals do not match the SDK canonical signal order');
    }

    const proofHex = serializeProof(proof);
    const vkHex = serializeVerificationKey(vk);
    const publicSignalsHex = serializePublicSignals(publicSignals);
    if (proofHex.length !== 256 * 2 || vkHex.length !== 964 * 2 || publicSignalsHex.length !== 228 * 2) {
      throw new Error('Serialized proof, verification key, or public signals have an unexpected byte length');
    }

    fs.mkdirSync(fixtureDir, { recursive: true });
    fs.writeFileSync(path.join(fixtureDir, 'proof.hex'), proofHex + '\n');
    fs.writeFileSync(path.join(fixtureDir, 'verification-key.hex'), vkHex + '\n');
    fs.writeFileSync(path.join(fixtureDir, 'public-signals.hex'), publicSignalsHex + '\n');

    process.stdout.write(
      'Groth16 proof generated and verified; Soroban fixtures exported; byte layouts validated ' +
      '(proof=256 bytes, VK=964 bytes, public signals=228 bytes). ' +
      'Ephemeral CI keys are discarded and are not production keys.\n'
    );
  } finally {
    fs.rmSync(tempDir, { recursive: true, force: true });
  }
}

main().catch((error) => {
  process.stderr.write(String(error.stack || error) + '\n');
  process.exitCode = 1;
});
