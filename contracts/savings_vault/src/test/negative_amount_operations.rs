//! Negative amount operation tests (issue #74).
//!
//! The contract tracks amounts as signed `i128` values, so negative inputs
//! type-check and must be rejected explicitly at runtime. These tests verify
//! that negative deposits, withdrawals, and locks fail safely and leave all
//! balances (available, locked, and token custody) unchanged.

use super::*;
use soroban_sdk::testutils::Address as _;
use test_helpers::*;

#[test]
fn test_negative_deposit_rejected_and_balance_unchanged() {
    let env = test_env();
    let (contract_id, client, token_client, token_admin, _admin) = vault_with_sac(&env);
    let user = Address::generate(&env);

    token_admin.mint(&user, &1_000);
    client.deposit(&user, &500);

    let balance_before = client.get_balance(&user);
    let locked_before = client.get_locked_balance(&user);
    let user_tokens_before = token_client.balance(&user);
    let vault_tokens_before = token_client.balance(&contract_id);

    let result = client.try_deposit(&user, &-1);
    assert!(result.is_err(), "negative deposit must be rejected");

    assert_eq!(client.get_balance(&user), balance_before);
    assert_eq!(client.get_locked_balance(&user), locked_before);
    assert_eq!(token_client.balance(&user), user_tokens_before);
    assert_eq!(token_client.balance(&contract_id), vault_tokens_before);
}

#[test]
fn test_negative_withdrawal_rejected_and_balance_unchanged() {
    let env = test_env();
    let (contract_id, client, token_client, token_admin, _admin) = vault_with_sac(&env);
    let user = Address::generate(&env);

    token_admin.mint(&user, &1_000);
    client.deposit(&user, &500);

    let balance_before = client.get_balance(&user);
    let locked_before = client.get_locked_balance(&user);
    let user_tokens_before = token_client.balance(&user);
    let vault_tokens_before = token_client.balance(&contract_id);

    let result = client.try_withdraw(&user, &-1);
    assert!(result.is_err(), "negative withdrawal must be rejected");

    assert_eq!(client.get_balance(&user), balance_before);
    assert_eq!(client.get_locked_balance(&user), locked_before);
    assert_eq!(token_client.balance(&user), user_tokens_before);
    assert_eq!(token_client.balance(&contract_id), vault_tokens_before);
}

#[test]
fn test_negative_lock_rejected_and_balance_unchanged() {
    let env = test_env();
    let (contract_id, client, token_client, token_admin, _admin) = vault_with_sac(&env);
    let user = Address::generate(&env);

    set_ledger_timestamp(&env, 1_000);
    token_admin.mint(&user, &1_000);
    client.deposit(&user, &500);

    let balance_before = client.get_balance(&user);
    let locked_before = client.get_locked_balance(&user);
    let user_tokens_before = token_client.balance(&user);
    let vault_tokens_before = token_client.balance(&contract_id);

    let result = client.try_lock_funds(&user, &-1, &2_000);
    assert!(result.is_err(), "negative lock must be rejected");

    assert_eq!(client.get_balance(&user), balance_before);
    assert_eq!(client.get_locked_balance(&user), locked_before);
    assert_eq!(client.get_lock_summary(&user).active_count, 0);
    assert_eq!(token_client.balance(&user), user_tokens_before);
    assert_eq!(token_client.balance(&contract_id), vault_tokens_before);
}
