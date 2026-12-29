pub const SEED_GLOBAL_CONFIG: &[u8] = b"global_config";
pub const SEED_PRIZE_VAULT: &[u8] = b"prize_vault";
pub const SEED_CLUB_POOL: &[u8] = b"pool";
pub const SEED_CLUB_SOL_VAULT: &[u8] = b"vault";
pub const SEED_POSITION_LOCK: &[u8] = b"lock";
pub const SEED_REFERRER: &[u8] = b"referrer";
pub const SEED_REFERRAL_ESCROW: &[u8] = b"referral_escrow";
pub const SEED_REFERRAL_VAULT: &[u8] = b"referral_vault";
pub const SEED_PRIZE_CLAIM: &[u8] = b"claim";
pub const PLATFORM_TREASURY_PUBKEY_STR: &str = "5heNvZux98rKfig2mYjRe5sLsWcq1RrHLXGePFrM93w6";
pub const BPS_DENOMINATOR: u128 = 10_000;
pub const BUY_FEE_BPS: u128 = 100;
pub const SELL_FEE_BPS: u128 = 200;
pub const FEE_WINNERS_BPS: u128 = 5_000;
pub const FEE_REFERRAL_T1_BPS: u128 = 500;
pub const FEE_REFERRAL_T2_BPS: u128 = 300;
pub const FEE_REFERRAL_T3_BPS: u128 = 150;
pub const FEE_CREATOR_BPS: u128 = 50;
pub const FEE_PLATFORM_BPS: u128 = 4_000;
const _: () = assert!(
FEE_WINNERS_BPS
+ FEE_REFERRAL_T1_BPS
+ FEE_REFERRAL_T2_BPS
+ FEE_REFERRAL_T3_BPS
+ FEE_CREATOR_BPS
+ FEE_PLATFORM_BPS
== BPS_DENOMINATOR
);
pub const TOKEN_DECIMALS: u8 = 6;
pub const TOKEN_BASE_UNIT: u64 = 1_000_000;
pub const TOKEN_TOTAL_SUPPLY: u64 = 1_000_000_000 * TOKEN_BASE_UNIT;
pub const INITIAL_VIRTUAL_SOL_RESERVES: u128 = 30_000_000_000;
pub const INITIAL_VIRTUAL_TOKEN_RESERVES: u128 = 1_073_000_000 * (TOKEN_BASE_UNIT as u128);
pub const CREATOR_BOND_LAMPORTS: u64 = 500_000_000;
pub const ANTI_SNIPE_WINDOW_SECONDS: i64 = 300;
pub const ANTI_SNIPE_MAX_BUY_LAMPORTS: u64 = 2_500_000_000;
pub const DEEP_POOL_TRIGGER_LAMPORTS: u64 = 85_000_000_000;
pub const SEASON_SELL_CAP_BPS: u128 = 3_000;
pub const SEASON_VAULT_LOCK_BPS: u128 = 7_000;
pub const INSTALLMENT_MAX_COUNT: u8 = 3;
pub const INSTALLMENT_STEP_BPS: u128 = 1_000;
pub const INSTALLMENT_COOLDOWN_SECONDS: i64 = 30;
pub const LOCKED_XP_NUMERATOR: u128 = 150;
pub const LOCKED_XP_DENOMINATOR: u128 = 100;
pub const DEFAULT_SEASON_DURATION_SECONDS: i64 = 6 * 86_400;
pub const MIN_TIMELOCK_SECONDS: i64 = 48 * 3_600;
pub const MAX_URI_LEN: usize = 200;
