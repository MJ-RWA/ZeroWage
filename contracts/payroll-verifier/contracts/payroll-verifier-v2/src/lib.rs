#![no_std]

#[cfg(test)]
extern crate std;

use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short,
    crypto::bn254::{
        Bn254G1Affine, Bn254G2Affine, Fr,
        BN254_G1_SERIALIZED_SIZE, BN254_G2_SERIALIZED_SIZE,
    },
    vec, Address, Bytes, Env, IntoVal, String, Symbol, Vec, U256,
};

const ADMIN_KEY: Symbol = symbol_short!("ADMIN");
const VK_KEY: Symbol = symbol_short!("VK");
const VK_VERSION_KEY: Symbol = symbol_short!("VK_VER");
const VK_DIGEST_KEY: Symbol = symbol_short!("VK_HASH");
const APPROVAL_CONTRACT_KEY: Symbol = symbol_short!("APPR_CON");
const MAX_ID_LEN: u32 = 128;
const PUBLIC_SIGNAL_COUNT: u32 = 7;
// BN254 scalar-field modulus, big-endian. Public inputs must be canonical (< r).
const BN254_SCALAR_MODULUS: [u8; 32] = [
    0x30, 0x64, 0x4e, 0x72, 0xe1, 0x31, 0xa0, 0x29,
    0xb8, 0x50, 0x45, 0xb6, 0x81, 0x81, 0x58, 0x5d,
    0x28, 0x33, 0xe8, 0x48, 0x79, 0xb9, 0x70, 0x91,
    0x43, 0xe1, 0xf5, 0x93, 0xf0, 0x00, 0x00, 0x01,
];

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum VerifierV2Error {
    NotInitialized = 1,
    Unauthorized = 2,
    MalformedVerifyingKey = 3,
    VerificationKeyNotSet = 4,
    MalformedProof = 5,
    MalformedPublicSignals = 6,
    InvalidIdentifier = 7,
    PublicSignalMismatch = 8,
    ProofVerificationFailed = 9,
    StatementAlreadyRecorded = 10,
    ApprovalContractNotSet = 11,
    ApprovalMissing = 12,
    ApprovalThresholdNotMet = 13,
}

#[contracttype]
#[derive(Clone)]
pub struct PayrollRunV2 {
    pub employer: String,
    pub cycle_id: String,
    pub total: u32,
    pub min_salary: u32,
    pub n_recipients: u32,
    pub statement_binding: Bytes,
    pub verification_key_version: u32,
    pub verification_key_digest: Bytes,
    pub timestamp: u64,
}

#[derive(Clone)]
struct VerificationKey {
    alpha: Bn254G1Affine,
    beta: Bn254G2Affine,
    gamma: Bn254G2Affine,
    delta: Bn254G2Affine,
    ic: Vec<Bn254G1Affine>,
}

#[derive(Clone)]
struct Proof {
    a: Bn254G1Affine,
    b: Bn254G2Affine,
    c: Bn254G1Affine,
}

fn take<const N: usize>(
    bytes: &Bytes,
    pos: &mut u32,
    error: VerifierV2Error,
) -> Result<[u8; N], VerifierV2Error> {
    let end = pos.checked_add(N as u32).ok_or(error)?;
    if end > bytes.len() {
        return Err(error);
    }
    let mut out = [0u8; N];
    bytes.slice(*pos..end).copy_into_slice(&mut out);
    *pos = end;
    Ok(out)
}

impl VerificationKey {
    fn from_bytes(env: &Env, bytes: &Bytes) -> Result<Self, VerifierV2Error> {
        let mut pos = 0u32;
        let error = VerifierV2Error::MalformedVerifyingKey;
        let alpha = Bn254G1Affine::from_array(
            env, &take::<BN254_G1_SERIALIZED_SIZE>(bytes, &mut pos, error)?,
        );
        let beta = Bn254G2Affine::from_array(
            env, &take::<BN254_G2_SERIALIZED_SIZE>(bytes, &mut pos, error)?,
        );
        let gamma = Bn254G2Affine::from_array(
            env, &take::<BN254_G2_SERIALIZED_SIZE>(bytes, &mut pos, error)?,
        );
        let delta = Bn254G2Affine::from_array(
            env, &take::<BN254_G2_SERIALIZED_SIZE>(bytes, &mut pos, error)?,
        );
        let ic_len = u32::from_be_bytes(take::<4>(bytes, &mut pos, error)?);
        // Seven public inputs require eight IC points (IC[0] plus one per signal).
        if ic_len != PUBLIC_SIGNAL_COUNT + 1 {
            return Err(error);
        }
        let mut ic = Vec::new(env);
        for _ in 0..ic_len {
            ic.push_back(Bn254G1Affine::from_array(
                env, &take::<BN254_G1_SERIALIZED_SIZE>(bytes, &mut pos, error)?,
            ));
        }
        if pos != bytes.len() {
            return Err(error);
        }
        Ok(Self { alpha, beta, gamma, delta, ic })
    }
}

impl Proof {
    fn from_bytes(env: &Env, bytes: &Bytes) -> Result<Self, VerifierV2Error> {
        let mut pos = 0u32;
        let error = VerifierV2Error::MalformedProof;
        let a = Bn254G1Affine::from_array(
            env, &take::<BN254_G1_SERIALIZED_SIZE>(bytes, &mut pos, error)?,
        );
        let b = Bn254G2Affine::from_array(
            env, &take::<BN254_G2_SERIALIZED_SIZE>(bytes, &mut pos, error)?,
        );
        let c = Bn254G1Affine::from_array(
            env, &take::<BN254_G1_SERIALIZED_SIZE>(bytes, &mut pos, error)?,
        );
        if pos != bytes.len() {
            return Err(error);
        }
        Ok(Self { a, b, c })
    }
}

fn scalar_modulus(env: &Env) -> U256 {
    U256::from_be_bytes(env, &Bytes::from_array(env, &BN254_SCALAR_MODULUS))
}

fn parse_public_signals(env: &Env, bytes: &Bytes) -> Result<Vec<Fr>, VerifierV2Error> {
    let mut pos = 0u32;
    let error = VerifierV2Error::MalformedPublicSignals;
    let count = u32::from_be_bytes(take::<4>(bytes, &mut pos, error)?);
    if count != PUBLIC_SIGNAL_COUNT {
        return Err(error);
    }
    let mut signals = Vec::new(env);
    for _ in 0..count {
        let raw = take::<32>(bytes, &mut pos, error)?;
        let value = U256::from_be_bytes(env, &Bytes::from_array(env, &raw));
        // Fr equality can be representation-sensitive; reject aliases >= r.
        if value >= scalar_modulus(env) {
            return Err(error);
        }
        signals.push_back(Fr::from_u256(value));
    }
    if pos != bytes.len() {
        return Err(error);
    }
    Ok(signals)
}

fn validate_identifier(value: &String) -> Result<Bytes, VerifierV2Error> {
    let bytes = value.to_bytes();
    if bytes.is_empty() || bytes.len() > MAX_ID_LEN {
        return Err(VerifierV2Error::InvalidIdentifier);
    }
    for i in 0..bytes.len() {
        let byte = bytes.get(i).ok_or(VerifierV2Error::InvalidIdentifier)?;
        if byte < 0x20 || byte > 0x7e {
            return Err(VerifierV2Error::InvalidIdentifier);
        }
        if (i == 0 || i + 1 == bytes.len()) && byte == 0x20 {
            return Err(VerifierV2Error::InvalidIdentifier);
        }
    }
    Ok(bytes)
}

fn identity_digest(env: &Env, domain: &[u8], identifier: &Bytes) -> Fr {
    let mut preimage = Bytes::from_slice(env, domain);
    preimage.append(identifier);
    let digest = env.crypto().sha256(&preimage);
    let raw = Bytes::from_array(env, &digest.to_array());
    let digest_int = U256::from_be_bytes(env, &raw);
    // Match the SDK's unsigned big-endian SHA-256 reduction modulo r.
    Fr::from_u256(digest_int.rem_euclid(&scalar_modulus(env)))
}

fn verify_groth16(
    env: &Env,
    vk: VerificationKey,
    proof: Proof,
    signals: Vec<Fr>,
) -> Result<bool, VerifierV2Error> {
    if signals.len() != PUBLIC_SIGNAL_COUNT || vk.ic.len() != PUBLIC_SIGNAL_COUNT + 1 {
        return Err(VerifierV2Error::MalformedVerifyingKey);
    }
    let bn = env.crypto().bn254();
    let mut vk_x = vk.ic.get(0).unwrap();
    for (signal, point) in signals.iter().zip(vk.ic.iter().skip(1)) {
        let product = bn.g1_mul(&point, &signal);
        vk_x = bn.g1_add(&vk_x, &product);
    }
    let neg_a = -proof.a;
    let left = vec![env, neg_a, vk.alpha, vk_x, proof.c];
    let right = vec![env, proof.b, vk.beta, vk.gamma, vk.delta];
    Ok(bn.pairing_check(left, right))
}

#[contract]
pub struct PayrollVerifierV2;

fn admin(env: &Env) -> Result<Address, VerifierV2Error> {
    env.storage().instance().get(&ADMIN_KEY).ok_or(VerifierV2Error::NotInitialized)
}

#[contractimpl]
impl PayrollVerifierV2 {
    pub fn __constructor(env: Env, initial_admin: Address) {
        initial_admin.require_auth();
        env.storage().instance().set(&ADMIN_KEY, &initial_admin);
    }

    pub fn set_admin(env: Env, new_admin: Address) -> Result<(), VerifierV2Error> {
        let current = admin(&env)?;
        current.require_auth();
        env.storage().instance().set(&ADMIN_KEY, &new_admin);
        Ok(())
    }

    pub fn set_vk(env: Env, vk_bytes: Bytes) -> Result<(), VerifierV2Error> {
        let current = admin(&env)?;
        current.require_auth();
        let _validated = VerificationKey::from_bytes(&env, &vk_bytes)?;
        let current_version: u32 = env.storage().instance().get(&VK_VERSION_KEY).unwrap_or(0u32);
        let next_version = current_version
            .checked_add(1u32)
            .ok_or(VerifierV2Error::MalformedVerifyingKey)?;
        let digest = env.crypto().sha256(&vk_bytes);
        let digest_bytes = Bytes::from_array(&env, &digest.to_array());
        env.storage().instance().set(&VK_KEY, &vk_bytes);
        env.storage().instance().set(&VK_VERSION_KEY, &next_version);
        env.storage().instance().set(&VK_DIGEST_KEY, &digest_bytes);
        Ok(())
    }

    /// Configure the separately deployed wallet-authenticated approval gate.
    pub fn set_approval_contract(
        env: Env,
        approval_contract: Address,
    ) -> Result<(), VerifierV2Error> {
        let current = admin(&env)?;
        current.require_auth();
        env.storage().instance().set(&APPROVAL_CONTRACT_KEY, &approval_contract);
        Ok(())
    }

    /// Public signal encoding: u32 big-endian count (exactly 7), followed by
    /// seven 32-byte big-endian field elements in circuit-declared order.
    pub fn verify_and_record(
        env: Env,
        submitter: Address,
        employer: String,
        cycle_id: String,
        total: u32,
        min_salary: u32,
        n_recipients: u32,
        proof_bytes: Bytes,
        public_signals_bytes: Bytes,
    ) -> Result<bool, VerifierV2Error> {
        submitter.require_auth();
        let employer_bytes = validate_identifier(&employer)?;
        let cycle_bytes = validate_identifier(&cycle_id)?;

        let signals = parse_public_signals(&env, &public_signals_bytes)?;
        let expected_total = Fr::from_u256(U256::from_u32(&env, total));
        let expected_min = Fr::from_u256(U256::from_u32(&env, min_salary));
        let expected_count = Fr::from_u256(U256::from_u32(&env, n_recipients));
        let expected_employer = identity_digest(
            &env, b"zerowage:v2:employer:", &employer_bytes,
        );
        let expected_cycle = identity_digest(
            &env, b"zerowage:v2:cycle:", &cycle_bytes,
        );

        if min_salary == 0 || n_recipients == 0 || n_recipients > 20
            || signals.get(0).unwrap() != expected_total
            || signals.get(1).unwrap() != expected_min
            || signals.get(2).unwrap() != expected_count
            || signals.get(4).unwrap() != expected_employer
            || signals.get(5).unwrap() != expected_cycle
        {
            return Err(VerifierV2Error::PublicSignalMismatch);
        }

        // The statement binding is public signal 6 and is constrained by the
        // v2 circuit to Poseidon(domain, employer digest, cycle digest, commitment).
        // Canonical approval identifier: domain prefix plus employer digest,
        // cycle digest, salary commitment, and the circuit-constrained binding.
        let mut statement_id = Bytes::from_slice(&env, b"zerowage:v2:statement:");
        statement_id.append(&public_signals_bytes.slice(4 + 4 * 32..4 + 5 * 32));
        statement_id.append(&public_signals_bytes.slice(4 + 5 * 32..4 + 6 * 32));
        statement_id.append(&public_signals_bytes.slice(4 + 3 * 32..4 + 4 * 32));
        statement_id.append(&public_signals_bytes.slice(4 + 6 * 32..4 + 7 * 32));
        let statement_hash = env.crypto().sha256(&statement_id);
        let statement_key = (
            symbol_short!("STMT"),
            Bytes::from_array(&env, &statement_hash.to_array()),
        );
        if env.storage().persistent().has(&statement_key) {
            return Err(VerifierV2Error::StatementAlreadyRecorded);
        }

        // Fail closed until the separately deployed approval contract reports
        // that this exact canonical statement has met its snapshotted threshold.
        let approval_contract: Address = env.storage().instance()
            .get(&APPROVAL_CONTRACT_KEY)
            .ok_or(VerifierV2Error::ApprovalContractNotSet)?;
        let approval_summary: Option<(u32, u32, bool)> = env.invoke_contract(
            &approval_contract,
            &Symbol::new(&env, "get_approval_summary"),
            (statement_id.clone(),).into_val(&env),
        );
        match approval_summary {
            None => return Err(VerifierV2Error::ApprovalMissing),
            Some((_policy_version, threshold, complete)) => {
                if threshold == 0 || !complete {
                    return Err(VerifierV2Error::ApprovalThresholdNotMet);
                }
            }
        }

        let binding_offset = 4u32 + 6u32 * 32u32;
        let binding = public_signals_bytes.slice(binding_offset..binding_offset + 32);

        let vk_bytes: Bytes = env.storage().instance().get(&VK_KEY)
            .ok_or(VerifierV2Error::VerificationKeyNotSet)?;
        let vk_version: u32 = env.storage().instance().get(&VK_VERSION_KEY)
            .ok_or(VerifierV2Error::VerificationKeyNotSet)?;
        let vk_digest: Bytes = env.storage().instance().get(&VK_DIGEST_KEY)
            .ok_or(VerifierV2Error::VerificationKeyNotSet)?;
        let vk = VerificationKey::from_bytes(&env, &vk_bytes)?;
        let proof = Proof::from_bytes(&env, &proof_bytes)?;
        if !verify_groth16(&env, vk, proof, signals)? {
            return Err(VerifierV2Error::ProofVerificationFailed);
        }

        env.storage().persistent().set(&statement_key, &true);
        let run = PayrollRunV2 {
            employer: employer.clone(),
            cycle_id: cycle_id.clone(),
            total,
            min_salary,
            n_recipients,
            statement_binding: binding,
            verification_key_version: vk_version,
            verification_key_digest: vk_digest,
            timestamp: env.ledger().timestamp(),
        };
        env.storage().persistent().set(&(employer.clone(), cycle_id.clone()), &run);
        env.events().publish(
            (symbol_short!("PAYROLL"), symbol_short!("VERIFIED")),
            (employer, cycle_id, total, min_salary, n_recipients),
        );
        Ok(true)
    }

    pub fn get_run(env: Env, employer: String, cycle_id: String) -> Option<PayrollRunV2> {
        env.storage().persistent().get(&(employer, cycle_id))
    }

    pub fn get_admin(env: Env) -> Result<Address, VerifierV2Error> {
        admin(&env)
    }

    pub fn get_verification_key_metadata(env: Env) -> Option<(u32, Bytes)> {
        let version: Option<u32> = env.storage().instance().get(&VK_VERSION_KEY);
        let digest: Option<Bytes> = env.storage().instance().get(&VK_DIGEST_KEY);
        match (version, digest) {
            (Some(v), Some(d)) => Some((v, d)),
            _ => None,
        }
    }
}

#[contract]
struct MockApprovalGate;

#[contractimpl]
impl MockApprovalGate {
    pub fn set_summary(env: Env, summary: Option<(u32, u32, bool)>) {
        env.storage().instance().set(&symbol_short!("SUMMARY"), &summary);
    }

    pub fn get_approval_summary(
        env: Env,
        _statement_id: Bytes,
    ) -> Option<(u32, u32, bool)> {
        env.storage().instance().get(&symbol_short!("SUMMARY")).unwrap_or(None)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use payroll_approval_v2::{PayrollApprovalV2, PayrollApprovalV2Client};
    use soroban_sdk::{testutils::Address as _, Env};

    #[test]
    fn verifier_fails_closed_when_canonical_statement_has_no_approval() {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let submitter = Address::generate(&env);
        let verifier_id = env.register(PayrollVerifierV2, (admin.clone(),));
        let approval_id = env.register(MockApprovalGate, ());
        MockApprovalGateClient::new(&env, &approval_id).set_summary(&None);
        let client = PayrollVerifierV2Client::new(&env, &verifier_id);
        client.set_approval_contract(&approval_id);

        let employer = String::from_str(&env, "GABC123");
        let cycle = String::from_str(&env, "2026-12");
        let employer_digest = identity_digest(
            &env, b"zerowage:v2:employer:", &validate_identifier(&employer).unwrap(),
        );
        let cycle_digest = identity_digest(
            &env, b"zerowage:v2:cycle:", &validate_identifier(&cycle).unwrap(),
        );

        let mut signals = Bytes::new(&env);
        signals.extend_from_array(&7u32.to_be_bytes());
        // total = 0, min_salary = 1, n_recipients = 1, commitment = 0
        signals.extend_from_array(&[0u8; 32]);
        let mut one = [0u8; 32];
        one[31] = 1;
        signals.extend_from_array(&one);
        signals.extend_from_array(&one);
        signals.extend_from_array(&[0u8; 32]);
        signals.extend_from_array(&employer_digest.to_bytes().to_array());
        signals.extend_from_array(&cycle_digest.to_bytes().to_array());
        signals.extend_from_array(&[0u8; 32]);

        let result = client.try_verify_and_record(
            &submitter,
            &employer,
            &cycle,
            &0,
            &1,
            &1,
            &Bytes::new(&env),
            &signals,
        );
        assert_eq!(result, Err(Ok(VerifierV2Error::ApprovalMissing)));
    }

    #[test]
    fn verifier_accepts_completed_approval_snapshot_before_loading_vk() {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let submitter = Address::generate(&env);
        let verifier_id = env.register(PayrollVerifierV2, (admin,));
        let approval_id = env.register(MockApprovalGate, ());
        MockApprovalGateClient::new(&env, &approval_id).set_summary(&Some((3u32, 2u32, true)));
        let client = PayrollVerifierV2Client::new(&env, &verifier_id);
        client.set_approval_contract(&approval_id);

        let employer = String::from_str(&env, "GABC123");
        let cycle = String::from_str(&env, "2026-12");
        let employer_digest = identity_digest(
            &env, b"zerowage:v2:employer:", &validate_identifier(&employer).unwrap(),
        );
        let cycle_digest = identity_digest(
            &env, b"zerowage:v2:cycle:", &validate_identifier(&cycle).unwrap(),
        );

        let mut signals = Bytes::new(&env);
        signals.extend_from_array(&7u32.to_be_bytes());
        signals.extend_from_array(&[0u8; 32]);
        let mut one = [0u8; 32];
        one[31] = 1;
        signals.extend_from_array(&one);
        signals.extend_from_array(&one);
        signals.extend_from_array(&[0u8; 32]);
        signals.extend_from_array(&employer_digest.to_bytes().to_array());
        signals.extend_from_array(&cycle_digest.to_bytes().to_array());
        signals.extend_from_array(&[0u8; 32]);

        let result = client.try_verify_and_record(
            &submitter,
            &employer,
            &cycle,
            &0,
            &1,
            &1,
            &Bytes::new(&env),
            &signals,
        );
        // Completed approval passes the gate; the next fail-closed check is
        // the intentionally unconfigured verification key.
        assert_eq!(result, Err(Ok(VerifierV2Error::VerificationKeyNotSet)));
    }

    #[test]
    fn constructor_sets_admin_and_vk_requires_admin_auth() {
        let env = Env::default();
        env.mock_all_auths();
        let initial_admin = Address::generate(&env);
        let contract_id = env.register(PayrollVerifierV2, (initial_admin.clone(),));
        let client = PayrollVerifierV2Client::new(&env, &contract_id);
        assert_eq!(client.get_admin(), initial_admin);

        let malformed = Bytes::from_slice(&env, &[1u8; 12]);
        assert_eq!(
            client.try_set_vk(&malformed),
            Err(Ok(VerifierV2Error::MalformedVerifyingKey))
        );
    }

    #[test]
    fn verification_key_updates_are_versioned_and_fingerprinted() {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let contract_id = env.register(PayrollVerifierV2, (admin,));
        let client = PayrollVerifierV2Client::new(&env, &contract_id);

        // All-zero affine encodings represent the point at infinity. This
        // fixture validates the VK byte layout, not a usable production key.
        let mut vk = Bytes::new(&env);
        vk.extend_from_array(&[0u8; BN254_G1_SERIALIZED_SIZE]);
        vk.extend_from_array(&[0u8; BN254_G2_SERIALIZED_SIZE]);
        vk.extend_from_array(&[0u8; BN254_G2_SERIALIZED_SIZE]);
        vk.extend_from_array(&[0u8; BN254_G2_SERIALIZED_SIZE]);
        vk.extend_from_array(&(PUBLIC_SIGNAL_COUNT + 1).to_be_bytes());
        for _ in 0..(PUBLIC_SIGNAL_COUNT + 1) {
            vk.extend_from_array(&[0u8; BN254_G1_SERIALIZED_SIZE]);
        }

        client.set_vk(&vk);
        let first = client.get_verification_key_metadata().unwrap();
        assert_eq!(first.0, 1);
        let digest = env.crypto().sha256(&vk);
        assert_eq!(first.1, Bytes::from_array(&env, &digest.to_array()));

        client.set_vk(&vk);
        let second = client.get_verification_key_metadata().unwrap();
        assert_eq!(second.0, 2);
        assert_eq!(second.1, first.1);
    }

    #[test]
    fn rejects_public_signal_payloads_with_wrong_signal_count() {
        let env = Env::default();
        let mut malformed = Bytes::new(&env);
        malformed.extend_from_array(&6u32.to_be_bytes());
        for _ in 0..6 {
            malformed.extend_from_array(&[0u8; 32]);
        }
        assert_eq!(
            parse_public_signals(&env, &malformed),
            Err(VerifierV2Error::MalformedPublicSignals)
        );
    }

    #[test]
    fn rejects_noncanonical_bn254_field_elements() {
        let env = Env::default();
        let mut payload = Bytes::new(&env);
        payload.extend_from_array(&7u32.to_be_bytes());
        payload.extend_from_array(&BN254_SCALAR_MODULUS);
        for _ in 1..7 {
            payload.extend_from_array(&[0u8; 32]);
        }
        assert_eq!(
            parse_public_signals(&env, &payload),
            Err(VerifierV2Error::MalformedPublicSignals)
        );
    }

    fn approval_statement_from_signals(env: &Env, public_signals: &Bytes) -> Bytes {
        assert_eq!(public_signals.len(), 4 + 7 * 32);
        let mut statement_id = Bytes::from_slice(env, b"zerowage:v2:statement:");
        statement_id.append(&public_signals.slice(4 + 4 * 32..4 + 5 * 32));
        statement_id.append(&public_signals.slice(4 + 5 * 32..4 + 6 * 32));
        statement_id.append(&public_signals.slice(4 + 3 * 32..4 + 4 * 32));
        statement_id.append(&public_signals.slice(4 + 6 * 32..4 + 7 * 32));
        statement_id
    }

    fn read_hex_fixture(name: &str) -> std::vec::Vec<u8> {
        let directory = std::env::var("ZEROWAGE_V2_FIXTURE_DIR")
            .expect("CI must provide generated v2 Groth16 fixtures");
        let path = std::path::Path::new(&directory).join(name);
        let contents = std::fs::read_to_string(path).expect("fixture must be readable");
        let hex = contents.trim();
        assert_eq!(hex.len() % 2, 0, "fixture hex must have an even length");
        (0..hex.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).expect("valid hex"))
            .collect::<std::vec::Vec<u8>>()
    }

    #[test]
    fn generated_groth16_proof_verifies_in_soroban_host_and_records_payroll() {
        // This test consumes a fresh proof/VK generated by the CI-only
        // ephemeral setup. It exercises the actual Soroban host pairing call
        // through verify_and_record, not merely snarkjs verification.
        if std::env::var("ZEROWAGE_V2_FIXTURE_DIR").is_err() {
            std::eprintln!("Skipping generated-proof integration test outside configured CI fixture run");
            return;
        }

        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let submitter = Address::generate(&env);
        let verifier_id = env.register(PayrollVerifierV2, (admin,));

        // Exercise the deployed approval contract itself, not a permissive mock.
        let approval_admin = Address::generate(&env);
        let approver_one = Address::generate(&env);
        let approver_two = Address::generate(&env);
        let approval_id = env.register(PayrollApprovalV2, (approval_admin,));
        let approval_client = PayrollApprovalV2Client::new(&env, &approval_id);
        let mut approvers = Vec::new(&env);
        approvers.push_back(approver_one.clone());
        approvers.push_back(approver_two.clone());
        assert_eq!(approval_client.set_policy(&approvers, &2), 1);

        let client = PayrollVerifierV2Client::new(&env, &verifier_id);
        client.set_approval_contract(&approval_id);

        let proof = Bytes::from_slice(&env, &read_hex_fixture("proof.hex"));
        let vk = Bytes::from_slice(&env, &read_hex_fixture("verification-key.hex"));
        let signals = Bytes::from_slice(&env, &read_hex_fixture("public-signals.hex"));

        // The approval contract and verifier must derive the same canonical
        // statement ID from the exact public signals emitted by the circuit.
        let statement_id = approval_statement_from_signals(&env, &signals);
        assert_eq!(approval_client.approve(&statement_id, &approver_one), 1);

        // One of two required approvals is insufficient to finalize payroll.
        client.set_vk(&vk);
        let pending = client.try_verify_and_record(
            &submitter,
            &String::from_str(&env, "GABC123"),
            &String::from_str(&env, "2026-12"),
            &18500,
            &2800,
            &5,
            &proof,
            &signals,
        );
        assert_eq!(pending, Err(Ok(VerifierV2Error::ApprovalThresholdNotMet)));

        assert_eq!(approval_client.approve(&statement_id, &approver_two), 2);
        assert_eq!(
            approval_client.get_approval_summary(&statement_id),
            Some((1, 2, true))
        );

        assert!(client.verify_and_record(
            &submitter,
            &String::from_str(&env, "GABC123"),
            &String::from_str(&env, "2026-12"),
            &18500,
            &2800,
            &5,
            &proof,
            &signals,
        ));

        let run = client.get_run(
            &String::from_str(&env, "GABC123"),
            &String::from_str(&env, "2026-12"),
        ).expect("verified payroll run must be persisted");
        assert_eq!(run.total, 18500);
        assert_eq!(run.min_salary, 2800);
        assert_eq!(run.n_recipients, 5);
        assert_eq!(run.verification_key_version, 1);
        assert_eq!(run.verification_key_digest, env.crypto().sha256(&vk).to_bytes().into());

        let replay = client.try_verify_and_record(
            &submitter,
            &String::from_str(&env, "GABC123"),
            &String::from_str(&env, "2026-12"),
            &18500,
            &2800,
            &5,
            &proof,
            &signals,
        );
        assert_eq!(replay, Err(Ok(VerifierV2Error::StatementAlreadyRecorded)));
    }

    #[test]
    fn rejects_noncanonical_identity_strings() {
        let env = Env::default();
        assert!(validate_identifier(&String::from_str(&env, " employer")).is_err());
        assert!(validate_identifier(&String::from_str(&env, "employer ")).is_err());
        assert!(validate_identifier(&String::from_str(&env, "employér")).is_err());
        assert!(validate_identifier(&String::from_str(&env, "employer-1")).is_ok());
    }
}
