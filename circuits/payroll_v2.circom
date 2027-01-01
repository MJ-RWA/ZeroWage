pragma circom 2.0.0;

include "node_modules/circomlib/circuits/bitify.circom";
include "node_modules/circomlib/circuits/comparators.circom";
include "node_modules/circomlib/circuits/poseidon.circom";

/*
 * ZeroWage Payroll Circuit v2
 *
 * This is a new circuit namespace. Do not overwrite the v1/v3 source or reuse
 * its R1CS, proving key, verification key, WASM, or generated verifier.
 *
 * Public signal order:
 *   0 total
 *   1 min_salary
 *   2 n_recipients
 *   3 commitment
 *   4 employer_digest
 *   5 cycle_digest
 *   6 statement_binding
 *
 * The first four signals preserve the existing payroll constraints.
 * employer_digest and cycle_digest bind the proof to a payroll identity.
 * statement_binding commits to the domain tag, identity digests, and salary
 * batch commitment so SDKs can derive one canonical statement identifier.
 */
template PayrollV2(n) {
    signal input salaries[n];

    signal input total;
    signal input min_salary;
    signal input n_recipients;
    signal input commitment;
    signal input employer_digest;
    signal input cycle_digest;
    signal input statement_binding;

    // Enforce u32 ranges inside the circuit, not only in the SDK.
    component salary_bits[n];
    for (var i = 0; i < n; i++) {
        salary_bits[i] = Num2Bits(32);
        salary_bits[i].in <== salaries[i];
    }

    component total_bits = Num2Bits(32);
    total_bits.in <== total;

    component min_salary_bits = Num2Bits(32);
    min_salary_bits.in <== min_salary;

    component min_salary_gt_zero = LessThan(32);
    min_salary_gt_zero.in[0] <== 0;
    min_salary_gt_zero.in[1] <== min_salary;
    min_salary_gt_zero.out === 1;

    // Enforce an actual active-recipient count in the supported range.
    component recipients_gt_zero = LessThan(5);
    recipients_gt_zero.in[0] <== 0;
    recipients_gt_zero.in[1] <== n_recipients;
    recipients_gt_zero.out === 1;

    component recipients_lte_capacity = LessThan(5);
    recipients_lte_capacity.in[0] <== n_recipients;
    recipients_lte_capacity.in[1] <== n + 1;
    recipients_lte_capacity.out === 1;

    signal running[n + 1];
    running[0] <== 0;
    for (var i = 0; i < n; i++) {
        running[i + 1] <== running[i] + salaries[i];
    }
    running[n] === total;

    component lt[n];
    component geq[n];
    signal is_active[n];
    signal active_and_geq[n];
    signal inactive_salary[n];

    for (var i = 0; i < n; i++) {
        lt[i] = LessThan(5);
        lt[i].in[0] <== i;
        lt[i].in[1] <== n_recipients;
        is_active[i] <== lt[i].out;

        geq[i] = GreaterEqThan(32);
        geq[i].in[0] <== salaries[i];
        geq[i].in[1] <== min_salary;

        active_and_geq[i] <== is_active[i] * geq[i].out;
        active_and_geq[i] === is_active[i];

        // Padded slots must be zero; otherwise hidden non-recipient amounts
        // could contribute to total without satisfying the active salary rule.
        inactive_salary[i] <== (1 - is_active[i]) * salaries[i];
        inactive_salary[i] === 0;
    }

    // Commit to every salary slot, not only the first eight. Poseidon(8)
    // chunks stay within circomlib's commonly supported input width; the final
    // chunk is zero-padded and the three chunk hashes are folded together.
    component salary_chunk_0 = Poseidon(8);
    component salary_chunk_1 = Poseidon(8);
    component salary_chunk_2 = Poseidon(8);
    for (var j = 0; j < 8; j++) {
        salary_chunk_0.inputs[j] <== salaries[j];
        salary_chunk_1.inputs[j] <== salaries[j + 8];
        if (j < 4) {
            salary_chunk_2.inputs[j] <== salaries[j + 16];
        } else {
            salary_chunk_2.inputs[j] <== 0;
        }
    }

    component salary_root = Poseidon(3);
    salary_root.inputs[0] <== salary_chunk_0.out;
    salary_root.inputs[1] <== salary_chunk_1.out;
    salary_root.inputs[2] <== salary_chunk_2.out;
    salary_root.out === commitment;

    // Domain-separated binding of employer, cycle, and salary commitment.
    // The fixed domain tag prevents accidental reuse as an unrelated Poseidon
    // application. SDKs must use this exact integer and field order.
    component statement_hash = Poseidon(4);
    statement_hash.inputs[0] <== 20261227;
    statement_hash.inputs[1] <== employer_digest;
    statement_hash.inputs[2] <== cycle_digest;
    statement_hash.inputs[3] <== commitment;
    statement_hash.out === statement_binding;
}

component main {public [
    total,
    min_salary,
    n_recipients,
    commitment,
    employer_digest,
    cycle_digest,
    statement_binding
]} = PayrollV2(20);
