use anchor_lang::prelude::*;

#[account]
pub struct GlobalConfig {
    /// Governance authority (Squads 3-of-5 hardware multisig on Mainnet)
    pub admin: Pubkey,
    /// Platform Treasury receiving the full 40% (4,000 bps) fee share
    pub treasury: Pubkey,
    /// Bump for the isolated prize_vault PDA
    pub prize_vault_bump: u8,
    /// Bump for the isolated referral_escrow PDA (pull-based claims)
    pub referral_escrow_bump: u8,
    /// Emergency circuit breaker flag
    pub paused: bool,
    /// Active season number (starts at 1)
    pub season_number: u64,
    /// Season duration in seconds (default 6 active days)
    pub season_duration_seconds: i64,
    /// Unix timestamp when current season ends
    pub season_ends_at: i64,
    /// Unix timestamp when the previous season ended (anchors 48h timelock + 7d staggered unlock)
    pub prev_season_ended_at: i64,
    /// Queued treasury update (48h public timelock)
    pub pending_treasury: Option<Pubkey>,
    pub pending_treasury_eta: i64,
    /// Queued admin transfer (48h public timelock)
    pub pending_admin: Option<Pubkey>,
    pub pending_admin_eta: i64,
    /// Lifetime counters for on-chain Proof-of-Reserves auditing
    pub total_clubs_launched: u64,
    pub total_fees_collected_lamports: u64,
    pub total_platform_fees_lamports: u64,
    pub total_prize_vault_inflows_lamports: u64,
    pub total_referral_accrued_lamports: u64,
    pub bump: u8,
}

impl GlobalConfig {
    pub const LEN: usize = 8  // discriminator
        + 32 // admin
        + 32 // treasury
        + 1  // prize_vault_bump
        + 1  // referral_escrow_bump
        + 1  // paused
        + 8  // season_number
        + 8  // season_duration_seconds
        + 8  // season_ends_at
        + 8  // prev_season_ended_at
        + 1 + 32 // pending_treasury Option<Pubkey>
        + 8  // pending_treasury_eta
        + 1 + 32 // pending_admin Option<Pubkey>
        + 8  // pending_admin_eta
        + 8  // total_clubs_launched
        + 8  // total_fees_collected_lamports
        + 8  // total_platform_fees_lamports
        + 8  // total_prize_vault_inflows_lamports
        + 8  // total_referral_accrued_lamports
        + 1; // bump
}

#[account]
pub struct ClubPool {
    /// Fixed-supply SPL token mint (MintTokens & FreezeAccount revoked)
    pub mint: Pubkey,
    /// Wallet that launched the club (receives 0.5% fee share; strictly 70% locked)
    pub creator: Pubkey,
    /// Real SOL lamports deposited in club_sol_vault (excluding rent exemption)
    pub sol_reserve_lamports: u64,
    /// Real tokens remaining in club_token_vault
    pub token_reserve: u64,
    /// Virtual reserves for constant-product curve pricing
    pub virtual_sol_reserves: u128,
    pub virtual_token_reserves: u128,
    /// Lifetime buy volume (off-chain normalized momentum indexer metric)
    pub cumulative_buy_volume_lamports: u64,
    /// Unix timestamp of launch (used for 300s anti-snipe & creator initial buy cap)
    pub launched_at: i64,
    /// True once club graduates to Champions Deep Pool (100% on-platform, zero external DEX exit)
    pub deep_pool_active: bool,
    /// Anti-rug bond escrowed in prize_vault PDA
    pub creator_bond_lamports: u64,
    pub creator_bond_forfeited: bool,
    /// Rolling 1h peak tracking for >35% unlock circuit breaker
    pub hourly_window_start: i64,
    pub hourly_high_price_scaled: u128,
    /// If > current unix timestamp, locked post-season unlocks are paused for 24h
    pub unlock_paused_until: i64,
    /// PDA bumps
    pub bump: u8,
    pub vault_bump: u8,
}

impl ClubPool {
    pub const LEN: usize = 8  // discriminator
        + 32 // mint
        + 32 // creator
        + 8  // sol_reserve_lamports
        + 8  // token_reserve
        + 16 // virtual_sol_reserves
        + 16 // virtual_token_reserves
        + 8  // cumulative_buy_volume_lamports
        + 8  // launched_at
        + 1  // deep_pool_active
        + 8  // creator_bond_lamports
        + 1  // creator_bond_forfeited
        + 8  // hourly_window_start
        + 16 // hourly_high_price_scaled
        + 8  // unlock_paused_until
        + 1  // bump
        + 1; // vault_bump
}

#[account]
pub struct PositionLock {
    pub owner: Pubkey,
    pub club_pool: Pubkey,
    /// Creators are permanently subject to LOCK_MODE_LOCKED (70% lock / 30% running budget)
    pub is_creator: bool,
    /// Season number to which this lock snapshot applies
    pub lock_season: u64,
    /// 0 = Unlocked (1.0x XP), 1 = 50/50 Balanced (1.25x XP), 2 = 30/70 Locked (1.5x XP)
    pub lock_mode: u8,
    /// Total tokens acquired during (or carried into) the active season
    pub season_bought_tokens: u64,
    /// Tokens sold against the running season/unlock budget
    pub season_sold_tokens: u64,
    /// Timestamp of last locked sell (10-min cooldown in-season, 30-min during unlock)
    pub last_sell_at: i64,
    /// Deterministic 0-12h stagger offset applied to post-season daily tranches
    pub unlock_stagger_seconds: i64,
    /// Creator tokens bought during the initial launch window (capped at 10% of supply)
    pub creator_launch_bought_tokens: u64,
    /// Season volume and XP points for leaderboard/prizes
    pub season_volume_lamports: u64,
    pub xp_points: u64,
    pub bump: u8,
}

impl PositionLock {
    pub const LEN: usize = 8  // discriminator
        + 32 // owner
        + 32 // club_pool
        + 1  // is_creator
        + 8  // lock_season
        + 1  // lock_mode
        + 8  // season_bought_tokens
        + 8  // season_sold_tokens
        + 8  // last_sell_at
        + 8  // unlock_stagger_seconds
        + 8  // creator_launch_bought_tokens
        + 8  // season_volume_lamports
        + 8  // xp_points
        + 1; // bump
}

#[account]
pub struct ReferrerProfile {
    pub user: Pubkey,
    pub upline: Option<Pubkey>,
    pub bump: u8,
}

impl ReferrerProfile {
    pub const LEN: usize = 8 + 32 + (1 + 32) + 1;
}

/// Pull-based claimable referral reward ledger for a single referrer wallet.
/// Prevents griefing or skipped payouts during swaps.
#[account]
pub struct ReferralVault {
    pub owner: Pubkey,
    pub claimable_lamports: u64,
    pub total_claimed_lamports: u64,
    pub bump: u8,
}

impl ReferralVault {
    pub const LEN: usize = 8 + 32 + 8 + 8 + 1;
}

#[account]
pub struct PrizeClaimRecord {
    pub season_number: u64,
    pub claimant: Pubkey,
    pub amount_lamports: u64,
    pub claimed_at: i64,
    pub bump: u8,
}

impl PrizeClaimRecord {
    pub const LEN: usize = 8 + 8 + 32 + 8 + 8 + 1;
}
