#![no_std]

use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, Address, Bytes,
    Env, Symbol, Vec,
};

const ADMIN_KEY: Symbol = symbol_short!("ADMIN");
const APPROVERS_KEY: Symbol = symbol_short!("APPRVRS");
const THRESHOLD_KEY: Symbol = symbol_short!("THRESH");
const POLICY_VERSION_KEY: Symbol = symbol_short!("POLICY_V");

const MAX_APPROVERS: u32 = 10;
const MAX_STATEMENT_ID_LEN: u32 = 256;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum ApprovalError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    UnauthorizedAdmin = 3,
    EmptyApproverSet = 4,
    TooManyApprovers = 5,
    InvalidThreshold = 6,
    DuplicateApprover = 7,
    NotAnApprover = 8,
    AlreadyApproved = 9,
    PolicyNotConfigured = 10,
    InvalidStatementId = 11,
    ApprovalAlreadyComplete = 12,
}

#[contracttype]
#[derive(Clone)]
pub struct ApprovalRecord {
    /// The policy is snapshotted when the first approval is recorded.
    pub policy_version: u32,
    pub threshold: u32,
    pub eligible_approvers: Vec<Address>,
    pub approvals: Vec<Address>,
    pub complete: bool,
}

#[contract]
pub struct PayrollApprovalV2;

fn admin(env: &Env) -> Result<Address, ApprovalError> {
    env.storage()
        .instance()
        .get(&ADMIN_KEY)
        .ok_or(ApprovalError::NotInitialized)
}

fn statement_key(env: &Env, statement_id: &Bytes) -> (Symbol, Bytes) {
    // Hash the caller-provided canonical statement identifier to keep storage
    // keys fixed-size. The SDK must define and use the canonical encoding.
    let digest = env.crypto().sha256(statement_id);
    (symbol_short!("APPROVAL"), Bytes::from_array(env, &digest.to_array()))
}

fn validate_policy(approvers: &Vec<Address>, threshold: u32) -> Result<(), ApprovalError> {
    let count = approvers.len();
    if count == 0 {
        return Err(ApprovalError::EmptyApproverSet);
    }
    if count > MAX_APPROVERS {
        return Err(ApprovalError::TooManyApprovers);
    }
    if threshold == 0 || threshold > count {
        return Err(ApprovalError::InvalidThreshold);
    }

    for i in 0..count {
        let candidate = approvers.get(i).unwrap();
        for j in (i + 1)..count {
            if candidate == approvers.get(j).unwrap() {
                return Err(ApprovalError::DuplicateApprover);
            }
        }
    }
    Ok(())
}

#[contractimpl]
impl PayrollApprovalV2 {
    /// Set the initial administrator. Soroban invokes this constructor once
    /// when the contract instance is created.
    pub fn __constructor(env: Env, initial_admin: Address) {
        initial_admin.require_auth();
        env.storage().instance().set(&ADMIN_KEY, &initial_admin);
        env.storage().instance().set(&POLICY_VERSION_KEY, &0u32);
    }

    /// Rotate administrator. The current administrator must authorize this call.
    pub fn set_admin(env: Env, new_admin: Address) -> Result<(), ApprovalError> {
        let current_admin = admin(&env)?;
        current_admin.require_auth();
        env.storage().instance().set(&ADMIN_KEY, &new_admin);
        env.events().publish(
            (symbol_short!("ADMIN"), symbol_short!("ROTATED")),
            new_admin,
        );
        Ok(())
    }

    /// Install a new allowlist and threshold. Existing payroll statements keep
    /// the policy snapshot captured when their first approval was recorded.
    pub fn set_policy(
        env: Env,
        approvers: Vec<Address>,
        threshold: u32,
    ) -> Result<u32, ApprovalError> {
        let current_admin = admin(&env)?;
        current_admin.require_auth();
        validate_policy(&approvers, threshold)?;

        let current_version: u32 = env
            .storage()
            .instance()
            .get(&POLICY_VERSION_KEY)
            .unwrap_or(0u32);
        let next_version = current_version
            .checked_add(1u32)
            .ok_or(ApprovalError::InvalidThreshold)?;

        env.storage().instance().set(&APPROVERS_KEY, &approvers);
        env.storage().instance().set(&THRESHOLD_KEY, &threshold);
        env.storage().instance().set(&POLICY_VERSION_KEY, &next_version);
        env.events().publish(
            (symbol_short!("POLICY"), symbol_short!("UPDATED")),
            (next_version, threshold, approvers.len()),
        );
        Ok(next_version)
    }

    /// Record approval from an allowlisted Stellar wallet. The address is not
    /// trusted merely because it was passed as an argument: it must authorize
    /// this invocation through Soroban's require_auth mechanism.
    pub fn approve(
        env: Env,
        statement_id: Bytes,
        approver: Address,
    ) -> Result<u32, ApprovalError> {
        if statement_id.is_empty() || statement_id.len() > MAX_STATEMENT_ID_LEN {
            return Err(ApprovalError::InvalidStatementId);
        }
        approver.require_auth();

        let key = statement_key(&env, &statement_id);
        let mut record: ApprovalRecord = match env.storage().persistent().get(&key) {
            Some(existing) => existing,
            None => {
                let configured_approvers: Vec<Address> = env
                    .storage()
                    .instance()
                    .get(&APPROVERS_KEY)
                    .ok_or(ApprovalError::PolicyNotConfigured)?;
                let threshold: u32 = env
                    .storage()
                    .instance()
                    .get(&THRESHOLD_KEY)
                    .ok_or(ApprovalError::PolicyNotConfigured)?;
                let policy_version: u32 = env
                    .storage()
                    .instance()
                    .get(&POLICY_VERSION_KEY)
                    .unwrap_or(0);

                ApprovalRecord {
                    policy_version,
                    threshold,
                    eligible_approvers: configured_approvers,
                    approvals: Vec::new(&env),
                    complete: false,
                }
            }
        };

        if record.complete {
            return Err(ApprovalError::ApprovalAlreadyComplete);
        }
        if !record.eligible_approvers.iter().any(|address| address == approver) {
            return Err(ApprovalError::NotAnApprover);
        }
        if record.approvals.iter().any(|address| address == approver) {
            return Err(ApprovalError::AlreadyApproved);
        }

        record.approvals.push_back(approver.clone());
        let count = record.approvals.len();
        record.complete = count >= record.threshold;

        env.storage().persistent().set(&key, &record);
        env.events().publish(
            (symbol_short!("PAYROLL"), symbol_short!("APPROVED")),
            (key.1, approver, count, record.threshold, record.complete),
        );

        Ok(count)
    }

    /// Read the approval state for a canonical statement identifier.
    pub fn get_approval_status(
        env: Env,
        statement_id: Bytes,
    ) -> Option<ApprovalRecord> {
        let key = statement_key(&env, &statement_id);
        env.storage().persistent().get(&key)
    }

    /// Compact read-only view used by the verifier contract for threshold enforcement.
    pub fn get_approval_summary(
        env: Env,
        statement_id: Bytes,
    ) -> Option<(u32, u32, bool)> {
        let key = statement_key(&env, &statement_id);
        let record: Option<ApprovalRecord> = env.storage().persistent().get(&key);
        record.map(|value| (value.policy_version, value.threshold, value.complete))
    }

    /// Read the currently configured administrator.
    pub fn get_admin(env: Env) -> Result<Address, ApprovalError> {
        admin(&env)
    }

    /// Read the current policy version and threshold.
    pub fn get_policy(env: Env) -> Result<(u32, u32, u32), ApprovalError> {
        let version: u32 = env
            .storage()
            .instance()
            .get(&POLICY_VERSION_KEY)
            .ok_or(ApprovalError::NotInitialized)?;
        let approvers: Vec<Address> = env
            .storage()
            .instance()
            .get(&APPROVERS_KEY)
            .ok_or(ApprovalError::PolicyNotConfigured)?;
        let threshold: u32 = env
            .storage()
            .instance()
            .get(&THRESHOLD_KEY)
            .ok_or(ApprovalError::PolicyNotConfigured)?;
        Ok((version, threshold, approvers.len()))
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::{testutils::Address as _, Env};

    fn setup() -> (Env, Address, Address, Address, Address) {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let alice = Address::generate(&env);
        let bob = Address::generate(&env);
        let contract_id = env.register(PayrollApprovalV2, (admin.clone(),));
        (env, contract_id, admin, alice, bob)
    }

    #[test]
    fn policy_requires_unique_approvers_and_valid_threshold() {
        let (env, contract_id, _admin, alice, bob) = setup();
        let client = PayrollApprovalV2Client::new(&env, &contract_id);
        let mut approvers = Vec::new(&env);
        approvers.push_back(alice.clone());
        approvers.push_back(bob.clone());
        assert_eq!(client.set_policy(&approvers, &2), 1);

        let mut duplicate = Vec::new(&env);
        duplicate.push_back(alice.clone());
        duplicate.push_back(alice);
        assert_eq!(
            client.try_set_policy(&duplicate, &1),
            Err(Ok(ApprovalError::DuplicateApprover))
        );

        assert_eq!(
            client.try_set_policy(&approvers, &0),
            Err(Ok(ApprovalError::InvalidThreshold))
        );
    }

    #[test]
    fn approval_requires_allowlisted_wallet_and_rejects_duplicates() {
        let (env, contract_id, _admin, alice, bob) = setup();
        let client = PayrollApprovalV2Client::new(&env, &contract_id);
        let mut approvers = Vec::new(&env);
        approvers.push_back(alice.clone());
        approvers.push_back(bob.clone());
        client.set_policy(&approvers, &2);

        let statement = Bytes::from_slice(&env, b"employer-1|cycle-2026-12|commitment");
        assert_eq!(client.approve(&statement, &alice), 1);
        assert_eq!(
            client.try_approve(&statement, &alice),
            Err(Ok(ApprovalError::AlreadyApproved))
        );

        let outsider = Address::generate(&env);
        assert_eq!(
            client.try_approve(&statement, &outsider),
            Err(Ok(ApprovalError::NotAnApprover))
        );

        assert_eq!(client.approve(&statement, &bob), 2);
        let status = client.get_approval_status(&statement).unwrap();
        assert!(status.complete);
        assert_eq!(status.approvals.len(), 2);
        assert_eq!(client.get_approval_summary(&statement), Some((1, 2, true)));
    }

    #[test]
    fn rejects_invalid_statement_ids_and_approvals_after_completion() {
        let (env, contract_id, _admin, alice, bob) = setup();
        let client = PayrollApprovalV2Client::new(&env, &contract_id);
        let mut approvers = Vec::new(&env);
        approvers.push_back(alice.clone());
        approvers.push_back(bob.clone());
        client.set_policy(&approvers, &1);

        let empty = Bytes::new(&env);
        assert_eq!(
            client.try_approve(&empty, &alice),
            Err(Ok(ApprovalError::InvalidStatementId))
        );

        let statement = Bytes::from_slice(&env, b"completed-statement");
        assert_eq!(client.approve(&statement, &alice), 1);
        assert_eq!(
            client.try_approve(&statement, &bob),
            Err(Ok(ApprovalError::ApprovalAlreadyComplete))
        );
        assert_eq!(client.get_approval_status(&statement).unwrap().approvals.len(), 1);
    }

    #[test]
    fn pending_statement_keeps_its_original_policy_snapshot() {
        let (env, contract_id, _admin, alice, bob) = setup();
        let client = PayrollApprovalV2Client::new(&env, &contract_id);
        let mut initial = Vec::new(&env);
        initial.push_back(alice.clone());
        initial.push_back(bob.clone());
        client.set_policy(&initial, &2);

        let statement = Bytes::from_slice(&env, b"statement-snapshot-test");
        client.approve(&statement, &alice);

        let charlie = Address::generate(&env);
        let mut replacement = Vec::new(&env);
        replacement.push_back(charlie.clone());
        client.set_policy(&replacement, &1);

        // Bob remains eligible under the statement's original two-of-two policy.
        assert_eq!(client.approve(&statement, &bob), 2);
        let status = client.get_approval_status(&statement).unwrap();
        assert_eq!(status.threshold, 2);
        assert_eq!(status.policy_version, 1);
        assert!(status.complete);

        // The new policy applies to statements created after the update.
        let new_statement = Bytes::from_slice(&env, b"statement-new-policy");
        assert_eq!(
            client.try_approve(&new_statement, &alice),
            Err(Ok(ApprovalError::NotAnApprover))
        );
        assert_eq!(client.approve(&new_statement, &charlie), 1);
    }
}
