# Vault Economic Risk Review

> **Status:** Review of the current implementation (pre-audit, testnet only)
>
> **Scope:** Savings Vault contract (`contracts/savings_vault/src/lib.rs`)
>
> **Important:** This contract is for educational and testnet use. It has not
> been audited and is not production- or mainnet-ready. This document describes
> economic assumptions and risk scenarios in the current code; it does not add
> or promise any contract behaviour.

---

## Purpose

Even a fee-free custody vault carries economic risk: users can misjudge what a
lock does, a configured token can behave differently than assumed, a single
admin key can affect availability, and there is no yield or revenue model to
pay for operations. This review collects those assumptions and scenarios for
users, integrators, and auditors. It is a companion to
[Vault Economic Assumptions and Fee Model Review](economic-assumptions-review.md),
[Vault Fee Model](vault-fee-model.md),
[Vault Custody Assumptions](vault-custody-assumptions.md), and
[Admin & Emergency Mechanism Threat Model](admin-pause-threat-model.md).

---

## 1. Current Behaviour (Baseline)

The points below are taken directly from `contracts/savings_vault/src/lib.rs`
and are the basis for the risk analysis in later sections:

- `initialize(admin, token)` runs once and stores `Admin`, `Token`, and
  `StorageVersion` in instance storage. It requires `admin.require_auth()` but
  does not validate the token contract's behaviour.
- `deposit(user, amount)` transfers `amount` from `user` to the contract via the
  configured token's `transfer()` and credits the user's internal balance 1:1.
- `withdraw(user, amount)` only touches the user's available (unlocked)
  balance. Matured lock funds are **not** included; they must be withdrawn via
  `withdraw_lock`.
- `lock_funds(user, amount, unlock_time)` moves `amount` from available balance
  into a new independent `LockEntry` with its own lock ID. Locks are never
  merged or overwritten.
- `withdraw_lock(user, lock_id)` transfers a matured, non-withdrawn lock once.
- `extend_lock(user, lock_id, new_unlock_time)` moves a lock's `unlock_time`
  later only; locks cannot be shortened.
- The contract charges **no fees** on any operation.
- `pause(admin, duration_secs)` and `unpause(admin)` toggle a time-bounded
  pause. During an active pause, `deposit`, `lock_funds`, and `extend_lock` are
  blocked; `withdraw` and `withdraw_lock` remain available.
- The admin can also call `transfer_admin`, `set_min_deposit_amount`,
  `set_max_lock_duration`, and `set_min_lock_duration`. The admin cannot move,
  reduce, or unlock user funds.
- There is no upgrade entrypoint and no admin fund-recovery function.

---

## 2. Lock Timing and Lock Incentives

### 2.1 No financial incentive to lock

Locking has **no direct financial benefit**. There is no interest, yield,
staking reward, fee discount, governance weight, or priority based on lock
duration. The name "Savings Vault" does not imply that a locked balance grows.

The only reason to lock is behavioural: a user chooses to make funds
unavailable for a period (a commitment device). Keeping funds unlocked is
strictly more flexible because available funds can be withdrawn at any time.

**Risk:** Product copy, SDKs, or mobile UI that imply locked balances "earn"
or "grow" would misrepresent the contract. Any future yield or bonus would be
a new economic feature requiring its own funding source, accounting
invariants, and tests, not a parameter change.

### 2.2 Lock timing assumptions

- Maturity is checked against the Soroban ledger timestamp
  (`env.ledger().timestamp()`), not wall-clock time. A lock is matured when
  `ledger_timestamp >= unlock_time` (inclusive).
- `lock_funds` rejects unlock times that are not strictly in the future.
- Admin-configured minimum and maximum lock durations constrain **new** locks
  only (`lock_funds`); they do not change existing lock records.
- A lock's `unlock_time` can only be moved later, by the lock owner via
  `extend_lock`, and `extend_lock` is blocked during a pause.
- Multiple locks mature independently and must be withdrawn individually with
  their lock IDs. Matured locks do not auto-credit the available balance.

**Risk scenarios:**

| Scenario | What actually happens | Risk for users/integrators |
| --- | --- | --- |
| User expects funds to return automatically at `unlock_time` | Principal stays in the `LockEntry` until `withdraw_lock` is called | User may believe funds are missing if the UI does not surface matured locks |
| User expects `withdraw()` to sweep matured locks | `withdraw()` only uses available balance and reverts if it exceeds that | Failed withdrawal or confusion about "locked" vs "withdrawable" |
| Ledger timestamp differs from wall-clock expectation | Maturity follows ledger time | Locks may mature slightly earlier or later than a user expects |
| Admin changes duration bounds later | Only new `lock_funds` calls are checked against the new bounds | Existing locks and their unlock times are unaffected |
| User creates many small locks | They must withdraw each lock separately and paginate reads | Operational burden and higher transaction costs |

### 2.3 Early withdrawal assumptions

**There is no early withdrawal mechanism for locked funds.** The contract
provides no penalty-based exit, no admin override, no partial unlock, and no
way to shorten a lock's `unlock_time`. Attempting `withdraw_lock` before
`unlock_time` fails with `LockNotMatured`; attempting to withdraw locked
principal through `withdraw` fails with `InsufficientBalance` once the
available balance is exhausted.

**Risk scenarios:**

- A user who locks funds intending to "break the lock with a fee" cannot do
  so; funds remain unavailable until the ledger timestamp reaches
  `unlock_time` and a separate `withdraw_lock` call succeeds.
- A user who loses access to the signing key for their address loses access
  to both available and locked balances; there is no recovery path.
- If the configured token blocks transfers (see §4), even a matured lock may
  not be withdrawable until the token allows transfers again.
- A user may be unable to pay Stellar network fees to submit `withdraw_lock`,
  so economic access to a matured lock also depends on having a fee-paying
  account or sponsor.

---

## 3. Token Transfer Behaviour

The vault's 1:1 accounting and solvency depend entirely on the configured token
behaving like a standard Stellar Asset Contract (SAC):

- **Standard transfers assumed.** On `deposit`, the contract credits the full
  requested amount after calling `transfer()`. It does not measure the actual
  amount received.
- **Fee-on-transfer / deflationary tokens.** If the token deducts a transfer
  fee or burns value on transfer, the vault credits more internally than it
  receives, creating a gap between the contract's real token balance and the
  sum of user balances. Withdrawals can then fail for later users.
- **Rebasing or balance-changing tokens.** The contract tracks balances in its
  own storage; external changes to the token balance are not reflected.
- **Blacklist, freeze, or pausable tokens.** If the token issuer can block the
  vault address or a user address, deposits and withdrawals can fail even
  though the vault's logic is correct. Matured locked funds may be stuck while
  transfers are blocked.
- **No token validation.** `initialize` accepts any `Address` without checking
  that it implements standard SAC behaviour. Deployers are responsible for
  choosing a trustworthy token.
- **Direct transfers to the contract address** are not credited to any user's
  internal balance.
- **Atomicity protects individual calls.** If a token transfer fails, the
  transaction reverts and the vault's internal balance or lock state is not
  changed. This protects consistency but does not remove the external token
  dependency.
- **Only one token.** The token address is recorded at initialization and has
  no setter, so the vault cannot switch tokens after deployment.

See [Vault Custody Assumptions §2](vault-custody-assumptions.md#2-what-the-vault-does-not-guarantee)
for the custody guarantees and non-guarantees.

---

## 4. Admin Risk and Pause

### 4.1 Admin powers and limits

The admin is a **single address** (no multi-signature or timelock).

**The admin can:**

- Pause the contract for a chosen positive duration and unpause it early.
- Transfer the admin role to another address (one step, no acceptance step;
  self-transfer and the contract's own address are rejected).
- Set `min_deposit_amount`, `max_lock_duration`, and `min_lock_duration` for
  future user operations.

**The admin cannot:**

- Withdraw, transfer, reduce, or reassign any user's balance or lock.
- Modify an existing lock's amount or shorten its `unlock_time`.
- Bypass `require_auth()` on user operations.
- Upgrade contract logic or change the configured token.
- Recover tokens from the contract outside normal user withdrawals.

### 4.2 Pause behaviour and risks

- A pause blocks `deposit`, `lock_funds`, and `extend_lock`.
- `withdraw` and `withdraw_lock` remain available during a pause, and read-only
  functions remain callable. The contract therefore does not freeze exits.
- Pauses are time-bounded per call: `pause(admin, duration_secs)` stores an
  expiry `now + duration_secs`, and an expired pause is cleared lazily on the
  next mutating call that checks `require_not_paused`. `is_paused()` and
  `get_config()` report an expired pause as not paused.
- Calling `pause` while already paused is allowed and refreshes the expiry.

**Risk scenarios:**

- **Compromised or malicious admin can deny service.** Because the admin can
  call `pause` again whenever a pause is about to expire, the per-call duration
  limit is not a hard cap on total denial-of-service time. Deposits, locks,
  and lock extensions can be blocked indefinitely; withdrawals remain open, so
  users can exit available and matured funds, but new deposits and locks are
  blocked.
- **Griefing through configuration.** The admin can set `min_deposit_amount`
  very high or set lock-duration bounds that reject normal use (including
  setting a minimum above the maximum, which the setters do not cross-check).
  This affects future calls, not existing balances or locks.
- **Admin key loss or typo.** `transfer_admin` is one-step and authenticated
  only by the current admin. A mistaken address or lost key means admin powers
  (pause/unpause and parameter setters) may become unusable; user withdrawals
  remain open because they do not depend on the admin.
- **Pause state is not a guarantee of safety.** Pausing stops new inbound
  operations, but it does not fix a bug, recover tokens, or protect funds
  already in the contract from token-level or contract-level failures.

See [Admin Role](admin-role.md) and
[Admin & Emergency Mechanism Threat Model](admin-pause-threat-model.md) for
the full breakdown.

---

## 5. User Misunderstanding Scenarios

These are common expectations that the current contract does **not** satisfy.
UI, SDK, and support copy should correct them explicitly:

1. **"Locked funds earn interest."** No — locks have no yield and no reward.
2. **"I can withdraw early with a fee or penalty."** No — there is no early
   exit from a lock; `unlock_time` cannot be shortened.
3. **"My funds become available automatically at unlock time."** No — matured
   locks must be claimed individually with `withdraw_lock`.
4. **"My total balance is available in `get_balance`."** No — `get_balance`
   returns only the available (unlocked) balance; use `get_balance_snapshot`
   or `get_locked_balance` for locked principal.
5. **"The vault takes a fee like a bank or exchange."** No — the vault charges
   no fees; only Stellar network fees apply.
6. **"The admin can recover my funds if I lose my key."** No — there is no
   admin recovery path.
7. **"Pausing the contract freezes withdrawals too."** No — pause blocks
   deposits, locks, and lock extensions, while withdrawals stay available.
8. **"The admin can take my funds."** No — the admin cannot move user balances
   or locks, but can deny new deposits/locks and change future limits.
9. **"The vault can switch to a better token later."** No — the token address
   is fixed at initialization.
10. **"This is audited or mainnet-ready because it is well documented."** No —
    it is for educational and testnet use and has not been audited.

---

## 6. Known Limitations

- **No yield or interest.** Deposits do not grow in value.
- **No early withdrawal.** Locked principal is unavailable until maturity and
  can only be released lock-by-lock via `withdraw_lock`.
- **No partial withdrawal of a single lock.** `withdraw_lock` releases the
  whole lock.
- **No token validation or switching.** Any token address is accepted once at
  initialization and cannot be changed.
- **External token risk.** Token freezes, blacklists, fees, rebasing, or
  issuer outage can block deposits/withdrawals or break 1:1 solvency.
- **Single-key admin.** No multi-signature, timelock, or two-step transfer;
  admin powers can be abused for denial of service, and key loss can remove
  admin capabilities.
- **Pause is per-call bounded, not cumulatively bounded.** A malicious admin
  can repeatedly re-pause deposits and locks.
- **No upgrade or recovery path.** Logic changes require a new deployment;
  there is no admin sweep or emergency recovery for stuck tokens.
- **No revenue model.** Because fees are zero, storage rent, deployment, and
  future audit costs need external funding.
- **Storage TTL.** Persistent entries can expire; the contract does not extend
  TTL automatically.
- **Linear scans.** Balance, lock-summary, and matured-lock helpers scan lock
  IDs; cost grows with the number of locks a user has ever created.
- **Event delivery is best-effort.** Off-chain consumers are not guaranteed
  delivery of on-chain events.
- **Documentation drift to verify before audit.** Some older docs describe
  behaviour that differs from the current source (for example, whether
  `withdraw()` includes matured locks or whether `extend_lock` exists). Use
  `contracts/savings_vault/src/lib.rs` as the source of truth and reconcile
  those docs before relying on them.

---

## 7. Open Questions for Pre-Audit and Community Review

- Should any pause duration cap or pause cooldown be enforced on-chain, rather
  than relying on per-call expiry that the admin can refresh?
- Should the admin be allowed to set mutually inconsistent `min_lock_duration`
  and `max_lock_duration` values, or should the setters cross-validate them?
- Is a one-step `transfer_admin` acceptable, or should a two-step
  nomination/acceptance flow be required before mainnet?
- Should the token address be validated at initialization beyond accepting an
  `Address`, and should token immutability be documented as a hard guarantee?
- Should there be a fee-free commitment that future versions cannot add fees?
- What is the intended funding source for storage TTL extension and audits
  given the no-fee model?

---

## 8. References

- [Vault Economic Assumptions and Fee Model Review](economic-assumptions-review.md)
- [Vault Fee Model](vault-fee-model.md)
- [Vault Custody Assumptions](vault-custody-assumptions.md)
- [Formal Accounting Invariants](accounting-invariants.md)
- [Admin Role](admin-role.md)
- [Admin & Emergency Mechanism Threat Model](admin-pause-threat-model.md)
- [Pause / Emergency Stop Design](pause-design.md)
- [Ledger Time and Locks](ledger-time-locks.md)
- [Upgrade Strategy](upgrade-strategy.md)
- [Contract implementation](../contracts/savings_vault/src/lib.rs)
