# Vault Parameter Mutability

> **Status:** Rules for the current implementation (testnet only)
>
> **Scope:** Savings Vault contract (`contracts/savings_vault/src/lib.rs`)
>
> **Important:** This contract is for educational and testnet use. It has not
> been audited and is not production- or mainnet-ready. This document records
> which parameters can change after deployment today and which must stay
> fixed unless a future contract version explicitly designs and migrates a
> change.

---

## Purpose

Unclear mutability rules make future contract upgrades unsafe: a setter added
later could alter custody, user expectations, or stored locks in ways that
existing integrations did not anticipate. This document states the current
classification, the reason for each rule, and what any future change implies
for upgrades and migration. It describes the contract as implemented in
`contracts/savings_vault/src/lib.rs`; it does not add new behaviour.

**Related documents:** [Vault Economic Risk Review](vault-economic-risk-review.md),
[Admin Role](admin-role.md), [Vault Fee Model](vault-fee-model.md),
[Storage Migration Guide](storage-migration.md),
[Storage Versioning](storage-versioning.md),
[Upgrade Strategy](upgrade-strategy.md),
[Post-Deployment Configuration Freezing Design](freeze-configuration-design.md).

---

## 1. Summary Table

| Parameter / state | Storage key | Classification | How it is set or changed | Why |
| --- | --- | --- | --- | --- |
| Token address | `DataKey::Token` (instance) | **Immutable** | Set once by `initialize(admin, token)`; no setter exists | Custody and 1:1 accounting are tied to one token; changing it would let an admin redirect backing or break solvency |
| Admin address | `DataKey::Admin` (instance) | **Mutable** | `initialize(admin, token)` then `transfer_admin(admin, new_admin)` | Key rotation must be possible without redeploying; powers are narrow (no access to user funds) |
| Initialized flag | `DataKey::Initialized` (instance) | **Immutable** (write-once) | Set by `initialize`; never cleared | Prevents re-initialization and re-setting admin/token |
| Storage version | `DataKey::StorageVersion` (instance) | **Mutable only through migrations** | Set to `STORAGE_VERSION` (`1`) by `initialize` / `try_migrate`; no public setter | Allows future storage-layout migrations while blocking unsupported downgrades |
| Lock amount, owner, `created_time`, `withdrawn`, `id` | `DataKey::Lock(user, id)` (persistent) | **Immutable per lock** | Written by `lock_funds`; only `withdrawn`/`amount` change internally on `withdraw_lock` | Existing lock records are user property; only the user's own claim clears them |
| Lock `unlock_time` | `DataKey::Lock(user, id)` (persistent) | **Owner-extendable only** | Set by `lock_funds`; `extend_lock` can only move it later | Prevents anyone (including the admin) from shortening or erasing a user's commitment |
| Lock rules: `min_deposit_amount` | `DataKey::MinDepositAmount` (instance) | **Mutable** | `set_min_deposit_amount(admin, min_amount)`; default `0` = disabled | Operational floor for new deposits, not existing balances |
| Lock rules: `max_lock_duration` | `DataKey::MaxLockDurationSecs` (instance) | **Mutable** | `set_max_lock_duration(admin, max_duration_secs)`; default `0` = unbounded | Bounds pathological new locks without touching existing locks |
| Lock rules: `min_lock_duration` | `DataKey::MinLockDurationSecs` (instance) | **Mutable** | `set_min_lock_duration(admin, min_duration_secs)`; default `0` = disabled | Same rationale as maximum duration; applies to new `lock_funds` calls only |
| Pause state and expiry | `DataKey::Paused`, `DataKey::PauseExpiry` (instance) | **Mutable** | `pause(admin, duration_secs)` (must be > 0) and `unpause(admin)`; expiry cleared lazily on mutating calls | Time-bounded emergency control; blocks deposits/locks/extensions but never withdrawals |
| Fees | none | **Not implemented; effectively zero** | No storage key, getter, or setter | The contract is fee-free; adding fees is a new economic feature, not a parameter change |

---

## 2. Why Each Parameter Is Classified That Way

### 2.1 Token address — immutable

`initialize` stores the token address in instance storage and requires the
admin's authorization. There is no `set_token` function. Every deposit,
withdrawal, and lock withdrawal reads `DataKey::Token` to build a token client
and call `transfer()`.

**Why immutable:** the vault's internal balances are 1:1 claims on that
specific token contract. Allowing an admin to swap the token would let them
point the vault at a token they control or a token with different behaviour,
which could make existing balances unbacked. Keeping it fixed makes the custody
asset a deployment-time commitment. The trade-off is that a broken or
blacklisted token cannot be replaced in place; recovery would require a new
contract and voluntary user migration.

**Note:** immutability of the address is not validation of the token. Any
`Address` is accepted at initialization without checking SAC behaviour (see
[Vault Economic Risk Review §3](vault-economic-risk-review.md#3-token-transfer-behaviour)).

### 2.2 Admin address — mutable

The admin is set in `initialize` and can be replaced with `transfer_admin`.
The call requires the current admin's `require_auth()`, must match stored
admin, rejects self-transfer, and rejects the contract's own address. It is a
single-step transfer with no acceptance step.

**Why mutable:** admin key rotation is needed if a key is rotated, retired,
or suspected compromised. Making admin permanently immutable would force a
redeploy to rotate keys. The risk is bounded because the admin cannot move or
edit user balances or locks, cannot change the token, and cannot upgrade the
contract; its powers are pause/unpause, admin transfer, and setting the three
configuration limits above.

### 2.3 Initialized flag — write-once

`DataKey::Initialized` is set by `initialize` and never cleared. Subsequent
`initialize` calls fail with `AlreadyInitialized`.

**Why write-once:** it is the guard that keeps admin and token setup
one-time. It is not a tunable parameter.

### 2.4 Storage version — migration-controlled

`DataKey::StorageVersion` starts at `STORAGE_VERSION` (`1`). `try_migrate`
maps legacy version `0` (missing key) to `1` and rejects versions newer than
the compiled constant with `StorageVersionUnsupported`. There is no public
setter.

**Why migration-controlled:** the version tracks the storage schema, not user
or admin preference. Allowing arbitrary writes would defeat the downgrade
guard. It changes only when a new contract version adds an explicit migration
branch.

### 2.5 Existing lock records — immutable except owner extension

Each `LockEntry` is created by `lock_funds` with its own ID, owner, amount,
`created_time`, `unlock_time`, and `withdrawn` flag. No admin function
modifies locks. Only the owner's `withdraw_lock` marks a matured lock
`withdrawn = true` and zeroes its amount after transferring tokens, and only
the owner's `extend_lock` can move `unlock_time` strictly later (and is
blocked while paused).

**Why:** a lock is the user's claim on specific principal with a promised
maturity. Allowing the admin or any caller to shorten it, split it, or change
its amount would break the lock guarantee and accounting invariants. Extending
is owner-authorized and only strengthens the commitment.

### 2.6 Lock rules and minimum deposit — mutable, forward-only

- `set_min_deposit_amount(admin, min_amount)` rejects negative values; `0`
  disables the floor.
- `set_max_lock_duration(admin, max_duration_secs)` and
  `set_min_lock_duration(admin, min_duration_secs)` use `0` to disable the
  respective bound.
- Getters return `0` when unset, so unset behaves as "no rule".

**Why mutable:** these are operational guardrails against dust deposits and
pathological lock durations. They are read only when handling a new `deposit`
or `lock_funds`, so changing them does not retroactively change any balance or
existing lock. **Known gap:** the two duration setters do not check each
other, so an admin can configure `min_lock_duration > max_lock_duration`,
which makes new locks fail; there is no cross-field validation in the current
code.

### 2.7 Pause state and expiry — mutable and time-bounded per call

`pause(admin, duration_secs)` requires `duration_secs > 0` and writes
`Paused = true` and `PauseExpiry = now + duration_secs`. `unpause(admin)`
clears both. An expired pause is treated as unpaused by reads and cleared
lazily on the next mutating call that invokes `require_not_paused` (`deposit`,
`lock_funds`, `extend_lock`). `withdraw` and `withdraw_lock` never check the
pause flag. Re-pausing while paused refreshes the expiry.

**Why mutable:** emergency response requires the admin to stop new inbound
operations quickly without affecting exits. Because the admin can re-pause
repeatedly, the duration is a per-call bound rather than a cumulative cap; see
[Vault Economic Risk Review §4.2](vault-economic-risk-review.md#42-pause-behaviour-and-risks).

### 2.8 Fees — none, and not a parameter

The vault has no fee storage, getter, or setter, and all balance operations
are exact 1:1. The fee specification and the framework required before fees
could be added are in [Vault Fee Model](vault-fee-model.md).

**Why not mutable:** adding a fee setter would change the economic terms users
relied on and break the current accounting invariants unless new invariants,
storage, and migration logic are designed first. If fees are ever introduced,
they must be a new versioned feature, not a hot-swapped parameter, and must
not apply retroactively to existing balances or locks.

---

## 3. Upgrade and Migration Implications

### 3.1 Current upgrade model

The contract has **no on-chain upgrade entrypoint** and no proxy. Deployed
logic cannot be replaced in place. Soroban storage versioning is limited to
`try_migrate` inside the compiled contract: it can only run when a new WASM is
deployed by some other mechanism, and today it only handles legacy v0 → v1.
Logic changes require deploying a new contract and asking users to withdraw
from the old contract and deposit into the new one (see
[Upgrade Strategy](upgrade-strategy.md)). Because the token address is
immutable and there is no admin sweep, users must move their own funds; any
stuck or forgotten balances remain in the old contract.

### 3.2 Rules future parameters must follow

1. **Custody-critical values stay immutable.** Token address and per-lock
   principal/maturity are immutable because changing them can break backing or
   user claims. Do not add setters that let an admin redirect custody, change
   an existing lock's amount, or shorten an existing lock.
2. **New mutable configuration must be forward-only.** New limits should be
   read when validating a new action and must not alter stored balances or
   existing `LockEntry` records. Document any admin-triggered effect on users
   who have not yet acted.
3. **Adding a storage key requires a storage version bump.** Increase
   `STORAGE_VERSION`, add an incremental migration arm in `try_migrate`, and
   make getters treat missing keys as a safe default (`0`/disabled is the
   existing pattern). Older WASM rejects newer versions with
   `StorageVersionUnsupported`, so rolling back to older code after a migration
   is not safe. See [Storage Migration Guide](storage-migration.md) and
   [Storage Versioning](storage-versioning.md).
4. **Never reinterpret existing keys.** Reusing or changing the meaning of an
   existing `DataKey` variant without migration corrupts live balances and
   locks. New parameters get new `DataKey` variants and `ContractConfig`
   fields, which is an ABI change for SDKs and indexers.
5. **Do not weaken invariants for a new parameter.** Any fee, yield, freeze,
   or recovery parameter changes the economic model and needs its own
   specification, threat model, and tests (see [Vault Fee Model](vault-fee-model.md)
   and [Accounting Invariants](accounting-invariants.md)).
6. **Admin rotation must preserve configuration.** `transfer_admin` only
   replaces `DataKey::Admin`; all other keys remain in instance storage. A
   future two-step rotation or freeze design must keep that property and
   document any new pending-admin storage key.

### 3.3 Freezing and future ideas (not implemented)

[Post-Deployment Configuration Freezing Design](freeze-configuration-design.md)
proposes optional `freeze_token`/`freeze_admin` controls, and
[Safe Admin Key Rotation Design](admin-rotation-design.md) proposes a two-step
nomination/acceptance flow. Neither is implemented in the current contract;
they are design proposals that would need new storage keys, version bumps, and
migration handling if adopted. Similarly, any future proxy/upgrade pattern
would change the trust model and must define which parameters remain
immutable behind the proxy.

---

## 4. Known Open Questions

- **Should `transfer_admin` become two-step?** The current single-step call
  can permanently lose admin control if the new address is mistyped or cannot
  sign. See [Safe Admin Key Rotation Design](admin-rotation-design.md).
- **Should lock duration bounds be cross-validated?** Currently `min` and
  `max` are independent and can be set inconsistently; should setters reject
  `min > max` or should a combined setter be used?
- **Should pause have a cumulative or hard maximum?** Per-call expiry can be
  refreshed indefinitely by the admin. Should there be a cooldown, a maximum
  pause length, or a guardian/multisig requirement before mainnet?
- **Should the token address be validated or replaceable under any
  conditions?** Current code accepts any `Address` and has no replacement path.
  If replacement is ever considered, how are existing balances protected and
  migrated?
- **Should mutable parameters be freezable?** Once real funds are present,
  should the admin be able to permanently freeze `min/max` limits, admin
  address, and token as proposed in
  [Post-Deployment Configuration Freezing Design](freeze-configuration-design.md)?
- **Who pays for storage TTL and operations?** The fee-free model has no
  revenue, and TTL extension is not automated; any future fee parameter must
  answer this without violating existing invariants.
- **How is `StorageVersion` tested across versions?** The migration guide
  notes migration-specific tests are still a TODO; future parameter additions
  need explicit v1 → v2 migration tests before deployment.
- **Should `get_version`/`ContractConfig.version` come from storage or stay
  hard-coded?** The version is currently a hard-coded string (`"0.1.0"`) in
  the WASM, separate from `STORAGE_VERSION` (`1`); the relationship between
  release version and storage version should be documented and kept
  consistent for future upgrades.
- **What happens to existing locks if lock rules change?** Current code
  applies new bounds only to new `lock_funds` calls; confirm this remains the
  intended rule for every future parameter (including any fee or yield
  setting).

---

## 5. Sources of Truth

- Contract implementation: [`contracts/savings_vault/src/lib.rs`](../contracts/savings_vault/src/lib.rs)
  (`initialize`, `transfer_admin`, `pause`/`unpause`, `set_*`, `lock_funds`,
  `extend_lock`, `withdraw*`, `get_config`, `try_migrate`, `DataKey`).
- Tests under `contracts/savings_vault/src/test/` (initialization, admin
  rotation, pause, lock duration/deposit limits, storage version, locks,
  accounting invariants).
- [Admin Role](admin-role.md), [Pause / Emergency Stop Design](pause-design.md),
  [Storage Migration Guide](storage-migration.md),
  [Upgrade Strategy](upgrade-strategy.md).
