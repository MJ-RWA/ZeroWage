'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { buildPayrollV2Statement } = require('./payroll_v2_statement');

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
