'use strict';

const { createHash } = require('node:crypto');
const { buildPoseidon } = require('circomlibjs');

const RECIPIENT_CAPACITY = 20;
const MAX_IDENTIFIER_BYTES = 128;
const MAX_U32 = (1n << 32n) - 1n;
const STATEMENT_DOMAIN = 20261227n;
const FIELD_MODULUS = 21888242871839275222246405745257275088548364400416034343698204186575808495617n;

function toFieldString(poseidon, values) {
  return poseidon.F.toObject(poseidon(values.map(BigInt))).toString();
}

function digestToField(domain, value) {
  // Restrict identifiers to printable ASCII so Soroban can hash the exact
  // same bytes without needing Unicode normalization on-chain.
  if (!value || value !== value.trim() || !/^[\x20-\x7E]+$/.test(value)) {
    throw new Error(domain + ' must be non-empty printable ASCII with no leading/trailing whitespace');
  }
  // Match the verifier's maximum identifier length before hashing on-chain.
  if (Buffer.byteLength(value, 'ascii') > MAX_IDENTIFIER_BYTES) {
    throw new Error(domain + ' must be at most 128 ASCII bytes');
  }
  const digest = createHash('sha256')
    .update('zerowage:v2:' + domain + ':', 'utf8')
    .update(value, 'ascii')
    .digest('hex');
  return (BigInt('0x' + digest) % FIELD_MODULUS).toString();
}

async function buildPayrollV2Statement(input) {
  const { employer, cycleId, salaries, minSalary } = input;
  if (typeof employer !== 'string' || typeof cycleId !== 'string') {
    throw new Error('employer and cycleId must be strings');
  }
  if (!Array.isArray(salaries) || salaries.length !== RECIPIENT_CAPACITY) {
    throw new Error('salaries must contain exactly 20 slots');
  }

  const amounts = salaries.map((value, index) => {
    let amount;
    try { amount = BigInt(value); } catch { throw new Error('salary[' + index + '] must be an integer'); }
    if (amount < 0n || amount > MAX_U32) throw new Error('salary[' + index + '] is outside u32 range');
    return amount;
  });

  let minimum;
  try { minimum = BigInt(minSalary); } catch { throw new Error('minSalary must be an integer'); }
  if (minimum <= 0n || minimum > MAX_U32) throw new Error('minSalary must be a positive u32');

  const firstInactive = amounts.findIndex((amount) => amount === 0n);
  const activeCount = firstInactive === -1 ? RECIPIENT_CAPACITY : firstInactive;
  if (activeCount === 0) throw new Error('at least one recipient is required');
  for (let i = 0; i < activeCount; i++) {
    if (amounts[i] < minimum) throw new Error('salary[' + i + '] is below minSalary');
  }
  for (let i = activeCount; i < RECIPIENT_CAPACITY; i++) {
    if (amounts[i] !== 0n) throw new Error('inactive salary slots must be zero and follow active slots');
  }

  const poseidon = await buildPoseidon();
  const chunkHashes = [];
  for (let chunk = 0; chunk < 3; chunk++) {
    const values = amounts.slice(chunk * 8, chunk * 8 + 8);
    while (values.length < 8) values.push(0n);
    chunkHashes.push(BigInt(toFieldString(poseidon, values)));
  }
  const commitment = BigInt(toFieldString(poseidon, chunkHashes));
  const total = amounts.reduce((sum, value) => sum + value, 0n);
  if (total > MAX_U32) throw new Error('total exceeds u32 range');

  const employerDigest = BigInt(digestToField('employer', employer));
  const cycleDigest = BigInt(digestToField('cycle', cycleId));
  const statementBinding = BigInt(toFieldString(poseidon, [
    STATEMENT_DOMAIN, employerDigest, cycleDigest, commitment,
  ]));

  return {
    total: total.toString(),
    min_salary: minimum.toString(),
    n_recipients: String(activeCount),
    commitment: commitment.toString(),
    employer_digest: employerDigest.toString(),
    cycle_digest: cycleDigest.toString(),
    statement_binding: statementBinding.toString(),
    publicSignals: [
      total, minimum, BigInt(activeCount), commitment,
      employerDigest, cycleDigest, statementBinding,
    ].map(String),
    salaries: amounts.map(String),
  };
}

function encodePayrollV2ApprovalStatement(publicSignals) {
  if (!Array.isArray(publicSignals) || publicSignals.length !== 7) {
    throw new Error('publicSignals must contain exactly seven field elements');
  }
  const fields = [publicSignals[4], publicSignals[5], publicSignals[3], publicSignals[6]];
  const encoded = fields.map((value, index) => {
    let field;
    try { field = BigInt(value); } catch { throw new Error('approval field[' + index + '] must be an integer'); }
    if (field < 0n || field >= FIELD_MODULUS) {
      throw new Error('approval field[' + index + '] is outside the BN254 scalar field');
    }
    return Buffer.from(field.toString(16).padStart(64, '0'), 'hex');
  });
  return Buffer.concat([Buffer.from('zerowage:v2:statement:', 'ascii'), ...encoded]);
}

function encodePayrollV2PublicSignals(publicSignals) {
  if (!Array.isArray(publicSignals) || publicSignals.length !== 7) {
    throw new Error('publicSignals must contain exactly seven field elements');
  }
  const encoded = publicSignals.map((value, index) => {
    let field;
    try { field = BigInt(value); } catch { throw new Error('publicSignals[' + index + '] must be an integer'); }
    if (field < 0n || field >= FIELD_MODULUS) {
      throw new Error('publicSignals[' + index + '] is outside the BN254 scalar field');
    }
    return Buffer.from(field.toString(16).padStart(64, '0'), 'hex');
  });
  return Buffer.concat([Buffer.from([0, 0, 0, 7]), ...encoded]);
}

module.exports = {
  buildPayrollV2Statement,
  encodePayrollV2PublicSignals,
  encodePayrollV2ApprovalStatement,
  RECIPIENT_CAPACITY,
  STATEMENT_DOMAIN,
};
