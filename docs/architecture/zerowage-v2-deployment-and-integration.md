# ZeroWage v2 deployment and integration sequence

> Status: implementation guide for the v2 source branch. This is not a deployment record, audit, or claim that the current contracts have passed compilation or end-to-end tests.

## Contract separation

Deploy two independent Soroban contracts from the v2 workspace:

1. `payroll-approval-v2`: administrator-managed approver allowlist, threshold, and wallet-authenticated statement approvals.
2. `payroll-verifier-v2`: administrator-managed Groth16 verification key, submitter-authenticated proof verification, and payroll-run storage.

The legacy v1 verifier is not migrated or modified by this flow.

## Required setup

1. Deploy `payroll-approval-v2` with the policy administrator address. The administrator must authorize the constructor invocation.
2. Deploy `payroll-verifier-v2` with the verifier administrator address. The administrator must authorize the constructor invocation.
3. Call `set_policy(approvers, threshold)` on the approval contract using the approval administrator.
4. Install the v2 Groth16 verification key with `set_vk(vk_bytes)` on the verifier. The key must have eight IC points for seven public signals.
5. Configure the approval contract address using `set_approval_contract(address)` on the verifier.

## Payroll statement and approval flow

1. Build the statement using `buildPayrollV2Statement` with exactly 20 salary slots, a positive u32 minimum salary, and printable-ASCII employer and cycle identifiers.
2. Generate a Groth16 proof using the v2 circuit and the matching generated artifacts. The circuit's public signal order is `total, min_salary, n_recipients, commitment, employer_digest, cycle_digest, statement_binding`.
3. Encode the seven public signals with `encodePayrollV2PublicSignals`.
4. Derive the approval identifier with `encodePayrollV2ApprovalStatement`. The exact byte layout is the ASCII prefix `zerowage:v2:statement:`, followed by the 32-byte big-endian employer digest, cycle digest, salary commitment, and statement binding.
5. Each allowlisted approver calls `approve(statement_id, approver_address)` and authorizes the invocation with that Stellar wallet. The policy and threshold are snapshotted when the first approval is recorded.
6. The employer/submitter calls `verify_and_record` on the verifier and authorizes the invocation. The verifier independently derives employer and cycle digests, checks the public metadata fields, requires the exact statement's approval threshold to be complete, verifies the Groth16 proof, and records the payroll run.

## Operational cautions

- Approvers should review the payroll metadata and statement commitment off-chain before approving the canonical statement ID. The contract only enforces the canonical identifier and wallet authorization; it does not provide a human-readable approval interface.
- A policy update does not alter an approval record after its first approval; that record retains its snapshotted approver set and threshold.
- The current verifier stores a boolean statement nullifier and payroll metadata. It does not yet persist a verification-key version or key digest with each run.
- The current source does not expose a separate commitment argument in `verify_and_record`; signal 3 is proof-bound and included in the circuit's statement binding.
- No v2 circuit artifacts, end-to-end proof fixtures, deployment IDs, or production audit evidence are included here.
- Do not deploy until Rust tests, WASM builds, Circom compilation, SDK tests, and an end-to-end proof/approval integration test pass against the exact generated verification key.
