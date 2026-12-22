//! Zero amount operation tests (issue #73).
//!
//! `deposit`, `withdraw`, and `lock_funds` must reject zero amounts and leave
//! both the available balance and the locked balance unchanged.

use super::*;
use test_helpers::*;

fn seed_user_with_lock(env: &Env, client: &SavingsVaultClient<'static>) -> Address {
    let user = new_user(env);
    set_ledger_timestamp(env, 1_000);
    deposit_balance(client, &user, 500);
    client.lock_funds(&user, &200, &5_000);
    assert_eq!(client.get_balance(&user), 300);
    assert_eq!(client.get_locked_balance(&user), 200);
    user
}

#[test]
fn test_zero_deposit_fails_and_leaves_balances_unchanged() {
    let env = test_env();
    let (_contract_id, client) = init_contract(&env);
    let user = seed_user_with_lock(&env, &client);

    let result = client.try_deposit(&user, &0);

    assert!(result.is_err(), "zero amount deposit must fail");
    assert_eq!(client.get_balance(&user), 300);
    assert_eq!(client.get_locked_balance(&user), 200);
}

#[test]
fn test_zero_withdrawal_fails_and_leaves_balances_unchanged() {
    let env = test_env();
    let (_contract_id, client) = init_contract(&env);
    let user = seed_user_with_lock(&env, &client);

    let result = client.try_withdraw(&user, &0);

    assert!(result.is_err(), "zero amount withdrawal must fail");
    assert_eq!(client.get_balance(&user), 300);
    assert_eq!(client.get_locked_balance(&user), 200);
}

#[test]
fn test_zero_lock_fails_and_leaves_balances_unchanged() {
    let env = test_env();
    let (_contract_id, client) = init_contract(&env);
    let user = seed_user_with_lock(&env, &client);

    let result = client.try_lock_funds(&user, &0, &5_000);

    assert!(result.is_err(), "zero amount lock must fail");
    assert_eq!(client.get_balance(&user), 300);
    assert_eq!(client.get_locked_balance(&user), 200);
}
