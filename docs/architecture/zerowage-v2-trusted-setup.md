# ZeroWage v2 trusted setup and artifact provenance

> Status: operational requirements and local integrity tooling. This is not evidence that a production ceremony has occurred, that the current CI setup is secure for production, or that the v2 verifier is audited or ready to deploy.

## Non-negotiable separation

The ephemeral Powers of Tau and Groth16 setup in `test_v2_groth16.js` exists only to create disposable CI fixtures and exercise serialization plus Soroban-host pairing verification. Its generated proving key and verification key must never be promoted to production. CI must continue deleting those temporary files.

A production v2 keyset must be generated from the reviewed v2 circuit source in a separate, publicly reviewable ceremony. Do not reuse v1 keys, CI-generated keys, developer-local keys, or artifacts whose source revision cannot be identified.

## Ceremony requirements

1. **Freeze the circuit.** Select an exact reviewed Git commit. Record its full commit SHA, the SHA-256 of `payroll_v2.circom`, and the exact Circom, circomlib, and snarkjs versions. Changes to the circuit or compiler toolchain require a new artifact set and ceremony.
2. **Reproducible Phase 1 input.** Select a Powers of Tau file from a recognized public ceremony. Record its origin, immutable download location, SHA-256, curve, power, and the result of the applicable snarkjs verification command. Do not silently generate a new single-party Phase 1 transcript and call it production-grade.
3. **Multi-party Phase 2.** Run a documented contribution ceremony with independently controlled participants. Publish the contribution sequence, participant identifiers, contribution hashes, final transcript hash, verification output, and a procedure for independent reproduction. At least one honest contribution must remain unknown to all other participants; a participant list or a hash alone does not prove this security assumption.
4. **Generate and verify the circuit-specific key.** Generate the zkey from the frozen R1CS and accepted Phase 1 transcript. Run `snarkjs zkey verify` against those exact inputs. Export the verification key from that final zkey; do not hand-edit either artifact.
5. **Independent review.** Have a second operator, using a clean environment, independently verify the transcript, zkey, exported verification key, circuit source hash, and tool versions. Publish the commands and outputs, excluding secret contribution material.
6. **Publish immutable artifacts.** Publish the final zkey, verification key, R1CS, WASM, transcript references, and manifest in versioned immutable storage. Record SHA-256 hashes and the source commit. Never put secret contribution entropy or private payroll witness data in the repository.
7. **Install with change control.** Compare the exported verification-key digest with the digest produced by the deployed contract after installation. Require an explicit administrator approval, a reviewed release record, and a rollback plan. A key rotation must increment the on-chain version and preserve the digest/version used by each payroll record.

## Artifact manifest

The repository includes `verify_v2_artifact_manifest.js`. It checks a production manifest against the actual bytes of the six required files: circuit source, R1CS, WASM, Phase 1 transcript, final zkey, and exported verification key. It also validates pinned source/toolchain metadata and the presence and hashes of contribution records.

Create a JSON manifest beside the artifacts, using this shape:

```json
{
  "schema_version": 1,
  "protocol": "zerowage-payroll-v2",
  "source_revision": "<full 40-character reviewed commit SHA>",
  "generated_at": "<UTC ISO-8601 timestamp>",
  "toolchain": {
    "circom": "<exact version>",
    "circomlib": "<exact version>",
    "snarkjs": "<exact version>"
  },
  "artifacts": {
    "circuit_source": { "path": "payroll_v2.circom", "sha256": "<64 lowercase hex>" },
    "r1cs": { "path": "payroll_v2.r1cs", "sha256": "<64 lowercase hex>" },
    "wasm": { "path": "payroll_v2.wasm", "sha256": "<64 lowercase hex>" },
    "ptau": { "path": "phase2_final.ptau", "sha256": "<64 lowercase hex>" },
    "zkey": { "path": "payroll_v2_final.zkey", "sha256": "<64 lowercase hex>" },
    "verification_key": { "path": "verification_key.json", "sha256": "<64 lowercase hex>" }
  },
  "ceremony": {
    "transcript_sha256": "<64 lowercase hex>",
    "contribution_count": 2,
    "participants": [
      { "id": "operator-1", "contribution_sha256": "<64 lowercase hex>" },
      { "id": "operator-2", "contribution_sha256": "<64 lowercase hex>" }
    ]
  }
}
```

Run `node verify_v2_artifact_manifest.js path/to/manifest.json` from `circuits/`. Artifact paths must be relative to the manifest and remain inside its directory. The verifier checks file hashes and metadata structure; it does not cryptographically validate the ceremony, prove participant independence, validate the circuit, or replace `snarkjs zkey verify` and independent review.

## Key lifecycle and on-chain controls

- Treat the verification key as immutable once a production payroll is recorded against it. Rotation installs a new key version; it must not rewrite historical records.
- Publish the SHA-256 digest of the exact serialized bytes passed to `set_vk`. Compare it with `get_verification_key_metadata` after installation.
- Preserve the source revision, manifest digest, serialized-key digest, contract IDs, network, ledger/transaction reference, and approver identities in the release record.
- Restrict verifier administration to a multisignature or otherwise independently controlled Stellar account. Do not use a single developer hot wallet for production administration.
- Rehearse rotation and rollback on testnet. A rollback must be an explicit new versioned installation, not a silent storage edit.
- Retain old public verification keys and manifests for historical verification. Never delete the evidence needed to reproduce an earlier payroll record.

## Release gate

Production deployment remains blocked until all of the following exist:

- a completed and independently verified multi-party ceremony;
- a manifest that passes local hash verification;
- independently reproduced `snarkjs zkey verify` and verification-key export;
- a positive and negative test matrix using the exact production verification key;
- testnet deployment and key-rotation evidence;
- independent review of circuit constraints, contract authorization, statement binding, nullifier behavior, and operational key custody.

The current CI-only Groth16 setup is an interoperability test, not a trusted setup. Passing its tests does not satisfy this release gate.
