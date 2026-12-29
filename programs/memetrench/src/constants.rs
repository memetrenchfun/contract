/// Canonical PDA seeds (isolated per program & per mint)
pub const SEED_GLOBAL_CONFIG: &[u8] = b"global_config";
pub const SEED_PRIZE_VAULT: &[u8] = b"prize_vault";
pub const SEED_CLUB_POOL: &[u8] = b"pool";
pub const SEED_CLUB_SOL_VAULT: &[u8] = b"vault";
pub const SEED_POSITION_LOCK: &[u8] = b"lock";
pub const SEED_REFERRER: &[u8] = b"referrer";
pub const SEED_REFERRAL_ESCROW: &[u8] = b"referral_escrow";
pub const SEED_REFERRAL_VAULT: &[u8] = b"referral_vault";
pub const SEED_PRIZE_CLAIM: &[u8] = b"claim";

/// Expected Mainnet Platform Treasury (receives full 40% trading fee share)
pub const PLATFORM_TREASURY_PUBKEY_STR: &str = "5heNvZux98rKfig2mYjRe5sLsWcq1RrHLXGePFrM93w6";

/// Basis points denominator (100.00%)
pub const BPS_DENOMINATOR: u128 = 10_000;

/// Trading fees
pub const BUY_FEE_BPS: u128 = 100; // 1.00%
pub const SELL_FEE_BPS: u128 = 200; // 2.00%

/// Exact 10,000 bps fee split: 50% / 9.5% (5% + 3% + 1.5%) / 0.5% / 40%
pub const FEE_WINNERS_BPS: u128 = 5_000; // 50.0% -> Top 10 Winners Prize Vault PDA
pub const FEE_REFERRAL_T1_BPS: u128 = 500; // 5.0% -> Tier 1 Referrer
pub const FEE_REFERRAL_T2_BPS: u128 = 300; // 3.0% -> Tier 2 Referrer
pub const FEE_REFERRAL_T3_BPS: u128 = 150; // 1.5% -> Tier 3 Referrer
pub const FEE_CREATOR_BPS: u128 = 50; // 0.5% -> Club Creator
pub const FEE_PLATFORM_BPS: u128 = 4_000; // 40.0% -> Platform Treasury

/// Compile-time invariant check: fee shares must always equal 100.00%
const _: () = assert!(
    FEE_WINNERS_BPS
        + FEE_REFERRAL_T1_BPS
        + FEE_REFERRAL_T2_BPS
        + FEE_REFERRAL_T3_BPS
        + FEE_CREATOR_BPS
        + FEE_PLATFORM_BPS
        == BPS_DENOMINATOR
);

/// Token parameters (fixed 1B supply, 6 decimals, authorities revoked at launch)
pub const TOKEN_DECIMALS: u8 = 6;
pub const TOKEN_BASE_UNIT: u64 = 1_000_000; // 10^6
pub const TOKEN_TOTAL_SUPPLY: u64 = 1_000_000_000 * TOKEN_BASE_UNIT;

/// Constant-product virtual curve reserves (prevents zero-division and sets smooth initial price)
pub const INITIAL_VIRTUAL_SOL_RESERVES: u128 = 30_000_000_000; // 30 SOL
pub const INITIAL_VIRTUAL_TOKEN_RESERVES: u128 = 1_073_000_000 * (TOKEN_BASE_UNIT as u128);

/// Fixed-point scale for spot price comparisons (circuit breaker peak tracking)
pub const PRICE_SCALE: u128 = 1_000_000_000;

/// Anti-rug creator bond (escrowed in Prize Vault PDA, NOT platform revenue)
pub const CREATOR_BOND_LAMPORTS: u64 = 500_000_000; // 0.5 SOL

/// Anti-snipe launch window guardrails
pub const ANTI_SNIPE_WINDOW_SECONDS: i64 = 300; // First 5 minutes after launch
pub const ANTI_SNIPE_MAX_BUY_LAMPORTS: u64 = 2_500_000_000; // 2.5 SOL max single non-creator buy
pub const CREATOR_INITIAL_BUY_MAX_SUPPLY_BPS: u128 = 1_000; // Creator initial buy <= 10% of supply

/// In-platform Champions Deep Pool transition (NO external DEX migration)
pub const DEEP_POOL_TRIGGER_LAMPORTS: u64 = 85_000_000_000; // 85 SOL real reserve

/// 3-Tier Position Lock Modes (Creators are strictly forced to LOCK_MODE_LOCKED)
pub const LOCK_MODE_UNLOCKED: u8 = 0; // 100% sellable anytime, 1.0x XP
pub const LOCK_MODE_BALANCED: u8 = 1; // 50% locked / 50% running budget, 1.25x XP (traders only)
pub const LOCK_MODE_LOCKED: u8 = 2; // 70% locked / 30% running budget, 1.5x XP (creators + traders)

/// Running Season Sell Budget (replaces legacy 3-installment count cap)
pub const SEASON_SELL_CAP_BPS: u128 = 3_000; // 30% sellable budget for 30/70 tier & creators
pub const SEASON_VAULT_LOCK_BPS: u128 = 7_000; // 70% locked until post-season unlock
pub const BALANCED_SELL_CAP_BPS: u128 = 5_000; // 50% sellable budget for 50/50 trader tier
pub const BALANCED_VAULT_LOCK_BPS: u128 = 5_000; // 50% locked until post-season unlock
pub const MAX_SELL_PER_TX_BPS: u128 = 1_000; // Max 10% of season position per transaction
pub const SELL_COOLDOWN_SECONDS: i64 = 600; // 10-minute cooldown between locked sells

/// Creator red-card rolling dump window (emitted for league points indexer)
pub const RED_CARD_WINDOW_SECONDS: i64 = 60;
pub const RED_CARD_SELL_BPS: u128 = 2_000; // >20% sold in 60s window = -3 league pts

/// Post-season staggered unlock schedule & emergency circuit breaker
pub const POST_SEASON_TIMELOCK_SECONDS: i64 = 48 * 3_600; // 48h timelock after season end
pub const POST_SEASON_DAILY_RELEASE_BPS: u128 = 1_000; // 10% unlocked per day over 7 days
pub const POST_SEASON_UNLOCK_DAYS: i64 = 7;
pub const POST_SEASON_MAX_STAGGER_SECONDS: i64 = 12 * 3_600; // Deterministic 0-12h per-position offset
pub const POST_SEASON_MAX_SELL_PER_TX_BPS: u128 = 500; // 5% max per tx during unlock window
pub const POST_SEASON_SELL_COOLDOWN_SECONDS: i64 = 1_800; // 30-min cooldown during unlock window
pub const UNLOCK_CIRCUIT_BREAKER_DROP_BPS: u128 = 3_500; // >35% drop in 1h pauses unlocks
pub const UNLOCK_CIRCUIT_BREAKER_WINDOW_SECONDS: i64 = 3_600; // 1-hour rolling window
pub const UNLOCK_CIRCUIT_BREAKER_PAUSE_SECONDS: i64 = 24 * 3_600; // 24-hour unlock pause

/// Retention XP multipliers (denominator = 100)
pub const XP_DENOMINATOR: u128 = 100;
pub const BALANCED_XP_NUMERATOR: u128 = 125; // 1.25x for 50/50 Balanced Lock
pub const LOCKED_XP_NUMERATOR: u128 = 150; // 1.50x for 30/70 Vault Lock

/// Season timing & governance timelock
pub const DEFAULT_SEASON_DURATION_SECONDS: i64 = 6 * 86_400; // 6 active days
pub const MIN_TIMELOCK_SECONDS: i64 = 48 * 3_600; // 48 hours
pub const MAX_URI_LEN: usize = 200;
