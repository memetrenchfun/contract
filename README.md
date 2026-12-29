# memetrench.fun — Solana Anchor Smart Contract (Devnet)

Public source repository for the unified **memetrench** Anchor 0.30.1 program powering [memetrench.fun](https://www.memetrench.fun) — the Memecoin Football League, 1v1 Combat Arena & 8-Lap Grand Prix on Solana.

- **Founder:** UI MUH'D
- **Website:** https://www.memetrench.fun
- **Program ID (Devnet):** `CinVB1zuZD1YqDkPSyGR6Whve5w4mxqoL4PKt9SxwqSz`
- **Source Path:** `programs/memetrench`

> **Status:** Devnet only — not audited yet.

# memetrench.fun — Solana Anchor Smart Contract Workspace

This workspace implements the isolated, on-platform Solana smart-contract architecture defined in `../memetrench_pool_blueprint.md`.

> **Status:** Scaffolding ready for local Rust/Anchor compilation, Devnet deployment, Trident fuzzing, and independent third-party security audits. Do **not** deploy to Mainnet before completing the checklist below.

## What Is Enforced On-Chain
1. **Exact `10,000 bps` Fee Split (`50 / 9.5 / 0.5 / 40`)** — compile-time asserted in `constants.rs` and checked integer-tested in `math.rs`:
   - `5,000 bps` (`50.0%`) → Isolated `prize_vault` PDA
   - `500 bps` (`5.0%`) → Tier 1 Referrer
   - `300 bps` (`3.0%`) → Tier 2 Referrer
   - `150 bps` (`1.5%`) → Tier 3 Referrer
   - `50 bps` (`0.5%`) → Club Creator (drawn from referral slice)
   - `4,000 bps` (`40.0%`) → Platform Treasury (`5heNvZux98rKfig2mYjRe5sLsWcq1RrHLXGePFrM93w6`)
   - Any missing upline tier and any 1–4 lamport rounding remainder routes automatically to the `prize_vault` PDA.
2. **Isolated PDA Pools (Zero Shared Blast Radius)** — every club gets its own `club_pool`, `club_sol_vault`, and `club_token_vault` PDAs. There is **no admin withdrawal instruction** for club SOL reserves.
3. **Immutable Fixed-Supply Tokens** — `launch_club` mints exactly `1,000,000,000` tokens (`6` decimals), escrows the `0.5 SOL` creator bond in `prize_vault`, and immediately **revokes both `MintTokens` and `FreezeAccount` authorities**.
4. **Launch Anti-Snipe Guard** — non-creator buys are capped at `2.5 SOL` during the first `300 seconds` after launch.
5. **Anti-Rug Season Vault Locks** — creators (and opted-in `1.5× XP` traders) keep `70%` locked during the active season and can sell up to `30%` via `3 × 10%` installments with a `30s` cooldown.
6. **Zero External DEX Migration** — reaching `85 SOL` real reserves sets `deep_pool_active = true` inside the same PDA. Liquidity remains permanently on-platform.
7. **Checked `u128` Math & Solvency Invariant** — constant-product quotes round in favor of pool solvency; every instruction asserts `club_sol_vault.lamports() >= rent_exempt_min + sol_reserve_lamports`.
8. **48-Hour Timelocked Multisig Governance** — treasury & admin updates require a `48h` public timelock.
9. **Pull-Based Referral Escrow PDA (`referral_escrow` + `ReferralVault`)** — referral commissions (`5% / 3% / 1.5%`) accrue in verified per-referrer `ReferralVault` PDAs and are withdrawn via `claim_referral_rewards` (Checks-Effects-Interactions, double-claim proof). Unlinked tiers route automatically to `prize_vault`.

## Build & Test Locally (Requires Solana CLI + Anchor 0.30.1)
```bash
cd contracts/memetrench
# 1. Run pure Rust unit tests (fee split, AMM rounding, solvency, XP)
cargo test --workspace

# 2. Generate & sync Program ID
anchor keys sync

# 3. Compile SBF binary + IDL
anchor build

# 4. Run full Anchor TypeScript integration tests (tests/memetrench.ts)
anchor test

# 5. Deploy to Devnet
anchor deploy --provider.cluster devnet
```

## Required Pre-Mainnet Audit & Hardening Items
- [x] Pull-based claimable referral balance PDA (`referral_escrow` + `ReferralVault`) with canonical PDA verification inside `verify_referral_vaults`.
- [x] Anti-skip `trader_referrer` PDA pinning in `TradeTokens` — linked traders cannot omit `trader_referrer` or their linked `ReferralVault` (`MissingReferralVault`).
- [x] Anchor TypeScript integration test suite (`tests/memetrench.ts`) covering launch, authority revocation, fee splits, anti-snipe cap, slippage guards, vault lock installments, pull-based referral claims, and season rollover.
- [x] Typed frontend Solana client helper (`/src/utils/memetrenchProgram.ts`) with exact `ClubPool` reserve decoder (`148` bytes) and all core instruction builders (`link_referrer`, `launch_club`, `buy_tokens`, `sell_tokens`, `initialize_referral_vault`, `claim_referral_rewards`) wired into `solanaActions.ts` and `LeagueContext.tsx`.
- [ ] Enforce **full arbitrary-depth referral cycle checks** via indexer + signed proof or bounded depth-3 upline graph.
- [ ] Replace `admin` key with a **Squads 3-of-5 hardware multisig** on Mainnet.
- [ ] Add **Trident fuzz / invariant tests** across 1,000,000+ randomized buy/sell/launch/rollover sequences.
- [ ] Complete **2 independent Solana security audits** + **Immunefi bug bounty**.
- [ ] Confirm `PLATFORM_TREASURY_PUBKEY_STR` matches your cold/multisig treasury when calling `initialize_global`.
- [ ] Run `./deploy-devnet.sh` from a machine with Rust/Anchor/Solana CLI and set `VITE_MEMETRENCH_PROGRAM_ID` to activate live on-chain swaps & claims.
