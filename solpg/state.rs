use anchor_lang::prelude::*;
#[account]
pub struct GlobalConfig {
pub admin: Pubkey,
pub treasury: Pubkey,
pub prize_vault_bump: u8,
pub referral_escrow_bump: u8,
pub paused: bool,
pub season_number: u64,
pub season_duration_seconds: i64,
pub season_ends_at: i64,
pub pending_treasury: Option<Pubkey>,
pub pending_treasury_eta: i64,
pub pending_admin: Option<Pubkey>,
pub pending_admin_eta: i64,
pub total_clubs_launched: u64,
pub total_fees_collected_lamports: u64,
pub total_platform_fees_lamports: u64,
pub total_prize_vault_inflows_lamports: u64,
pub total_referral_accrued_lamports: u64,
pub bump: u8,
}
impl GlobalConfig {
pub const LEN: usize = 8
+ 32
+ 32
+ 1
+ 1
+ 1
+ 8
+ 8
+ 8
+ 1 + 32
+ 8
+ 1 + 32
+ 8
+ 8
+ 8
+ 8
+ 8
+ 8
+ 1;
}
#[account]
pub struct ClubPool {
pub mint: Pubkey,
pub creator: Pubkey,
pub sol_reserve_lamports: u64,
pub token_reserve: u64,
pub virtual_sol_reserves: u128,
pub virtual_token_reserves: u128,
pub cumulative_buy_volume_lamports: u64,
pub launched_at: i64,
pub deep_pool_active: bool,
pub creator_bond_lamports: u64,
pub creator_bond_forfeited: bool,
pub bump: u8,
pub vault_bump: u8,
}
impl ClubPool {
pub const LEN: usize = 8
+ 32
+ 32
+ 8
+ 8
+ 16
+ 16
+ 8
+ 8
+ 1
+ 8
+ 1
+ 1
+ 1;
}
#[account]
pub struct PositionLock {
pub owner: Pubkey,
pub club_pool: Pubkey,
pub is_creator: bool,
pub lock_season: u64,
pub lock_enabled: bool,
pub season_bought_tokens: u64,
pub season_sold_tokens: u64,
pub installments_used: u8,
pub last_installment_at: i64,
pub season_volume_lamports: u64,
pub xp_points: u64,
pub bump: u8,
}
impl PositionLock {
pub const LEN: usize = 8
+ 32
+ 32
+ 1
+ 8
+ 1
+ 8
+ 8
+ 1
+ 8
+ 8
+ 8
+ 1;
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
