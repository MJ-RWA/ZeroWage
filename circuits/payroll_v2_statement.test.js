'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { buildPayrollV2Statement, encodePayrollV2PublicSignals, encodePayrollV2ApprovalStatement } = require('./payroll_v2_statement');

const salaries = [
  '3000', '4500', '2800', '5000', '3200',
  '0', '0', '0', '0', '0', '0', '0', '0', '0', '0',
  '0', '0', '0', '0', '0',
];

test('builds seven ordered public signals and commits to all 20 slots', async () => {
  const result = await buildPayrollV2Statement({
    employer: 'GABC123',
    cycleId: '2026-12',
    salaries,
    minSalary: '2800',
  });
  assert.equal(result.total, '18500');
  assert.equal(result.n_recipients, '5');
  assert.equal(result.publicSignals.length, 7);
  assert.equal(result.publicSignals[0], '18500');
  assert.equal(result.publicSignals[1], '2800');
  assert.equal(result.publicSignals[2], '5');
  assert.equal(result.publicSignals[3], result.commitment);
  assert.equal(result.publicSignals[4], result.employer_digest);
  assert.equal(result.publicSignals[5], result.cycle_digest);
  assert.equal(result.publicSignals[6], result.statement_binding);
});

test('rejects nonzero values after the first inactive slot', async () => {
  const invalid = salaries.slice();
  invalid[6] = '1';
  await assert.rejects(
    buildPayrollV2Statement({ employer: 'GABC123', cycleId: '2026-12', salaries: invalid, minSalary: '2800' }),
    /inactive salary slots/
  );
});

test('rejects under-minimum active salary', async () => {
  const invalid = salaries.slice();
  invalid[2] = '2799';
  await assert.rejects(
    buildPayrollV2Statement({ employer: 'GABC123', cycleId: '2026-12', salaries: invalid, minSalary: '2800' }),
    /below minSalary/
  );
});

test('rejects malformed batch size and non-canonical identity strings', async () => {
  await assert.rejects(
    buildPayrollV2Statement({ employer: 'GABC123', cycleId: '2026-12', salaries: ['1'], minSalary: '1' }),
    /exactly 20 slots/
  );
  await assert.rejects(
    buildPayrollV2Statement({ employer: ' GABC123', cycleId: '2026-12', salaries, minSalary: '2800' }),
    /printable ASCII/
  );
  await assert.rejects(
    buildPayrollV2Statement({ employer: 'GÁBC123', cycleId: '2026-12', salaries, minSalary: '2800' }),
    /printable ASCII/
  );
  await assert.rejects(
    buildPayrollV2Statement({ employer: 'GABC123', cycleId: '2026-12\n', salaries, minSalary: '2800' }),
    /printable ASCII/
  );
});


test('encodes the seven public signals in the verifier wire format', async () => {
  const result = await buildPayrollV2Statement({
    employer: 'GABC123',
    cycleId: '2026-12',
    salaries,
    minSalary: '2800',
  });
  const encoded = encodePayrollV2PublicSignals(result.publicSignals);
  assert.equal(encoded.length, 4 + 7 * 32);
  assert.deepEqual([...encoded.subarray(0, 4)], [0, 0, 0, 7]);
  assert.equal(BigInt('0x' + encoded.subarray(4, 36).toString('hex')).toString(), result.total);
  assert.equal(BigInt('0x' + encoded.subarray(4 + 6 * 32, 4 + 7 * 32).toString('hex')).toString(), result.statement_binding);
});

test('rejects malformed public-signal arrays and out-of-field values', () => {
  assert.throws(() => encodePayrollV2PublicSignals(['1']), /exactly seven/);
  assert.throws(() => encodePayrollV2PublicSignals(['-1', '0', '0', '0', '0', '0', '0']), /outside the BN254/);
});


test('approval statement identifier uses the canonical employer/cycle/commitment/binding order', async () => {
  const result = await buildPayrollV2Statement({
    employer: 'GABC123',
    cycleId: '2026-12',
    salaries,
    minSalary: '2800',
  });
  const statementId = encodePayrollV2ApprovalStatement(result.publicSignals);
  assert.equal(statementId.subarray(0, 22).toString('ascii'), 'zerowage:v2:statement:');
  assert.equal(statementId.length, 22 + 4 * 32);
  assert.equal(BigInt('0x' + statementId.subarray(22, 54).toString('hex')).toString(), result.employer_digest);
  assert.equal(BigInt('0x' + statementId.subarray(54, 86).toString('hex')).toString(), result.cycle_digest);
  assert.equal(BigInt('0x' + statementId.subarray(86, 118).toString('hex')).toString(), result.commitment);
  assert.equal(BigInt('0x' + statementId.subarray(118, 150).toString('hex')).toString(), result.statement_binding);
});

 
test('rejects employer and cycle identifiers above the verifier byte limit', async () => {
  await assert.rejects(
    buildPayrollV2Statement({ employer: 'E'.repeat(129), cycleId: '2026-12', salaries, minSalary: '2800' }),
    /at most 128 ASCII bytes/
  );
  await assert.rejects(
    buildPayrollV2Statement({ employer: 'GABC123', cycleId: 'C'.repeat(129), salaries, minSalary: '2800' }),
    /at most 128 ASCII bytes/
  );
});
