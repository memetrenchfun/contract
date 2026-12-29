use anchor_lang::prelude::*;
use anchor_lang::system_program::{self, Transfer as SolTransfer};
use anchor_spl::associated_token::AssociatedToken;
use anchor_spl::token::{
self, spl_token::instruction::AuthorityType, Mint, MintTo, SetAuthority, Token, TokenAccount,
Transfer as SplTransfer,
};
pub mod constants;
pub mod errors;
pub mod math;
pub mod state;
use constants::*;
use errors::MemetrenchError;
use math::*;
use state::*;
declare_id!("MTrcH11111111111111111111111111111111111111");
#[program]
pub mod memetrench {
use super::*;
pub fn initialize_global(
ctx: Context<InitializeGlobal>,
treasury: Pubkey,
season_duration_seconds: i64,
) -> Result<()> {
require!(
treasury != Pubkey::default(),
MemetrenchError::InvalidAddress
);
require!(
season_duration_seconds >= 3_600,
MemetrenchError::InvalidSeasonDuration
);
let clock = Clock::get()?;
let cfg = &mut ctx.accounts.global_config;
cfg.admin = ctx.accounts.admin.key();
cfg.treasury = treasury;
cfg.prize_vault_bump = ctx.bumps.prize_vault;
cfg.referral_escrow_bump = ctx.bumps.referral_escrow;
cfg.paused = false;
cfg.season_number = 1;
cfg.season_duration_seconds = season_duration_seconds;
cfg.season_ends_at = clock
.unix_timestamp
.checked_add(season_duration_seconds)
.ok_or(MemetrenchError::MathOverflow)?;
cfg.pending_treasury = None;
cfg.pending_treasury_eta = 0;
cfg.pending_admin = None;
cfg.pending_admin_eta = 0;
cfg.total_clubs_launched = 0;
cfg.total_fees_collected_lamports = 0;
cfg.total_platform_fees_lamports = 0;
cfg.total_prize_vault_inflows_lamports = 0;
cfg.total_referral_accrued_lamports = 0;
cfg.bump = ctx.bumps.global_config;
let rent_min = Rent::get()?.minimum_balance(0);
if ctx.accounts.prize_vault.lamports() < rent_min {
let diff = rent_min.saturating_sub(ctx.accounts.prize_vault.lamports());
system_program::transfer(
CpiContext::new(
ctx.accounts.system_program.to_account_info(),
SolTransfer {
from: ctx.accounts.admin.to_account_info(),
to: ctx.accounts.prize_vault.to_account_info(),
},
),
diff,
)?;
}
if ctx.accounts.referral_escrow.lamports() < rent_min {
let diff = rent_min.saturating_sub(ctx.accounts.referral_escrow.lamports());
system_program::transfer(
CpiContext::new(
ctx.accounts.system_program.to_account_info(),
SolTransfer {
from: ctx.accounts.admin.to_account_info(),
to: ctx.accounts.referral_escrow.to_account_info(),
},
),
diff,
)?;
}
emit!(GlobalInitialized {
admin: cfg.admin,
treasury: cfg.treasury,
season_number: cfg.season_number,
season_ends_at: cfg.season_ends_at,
});
Ok(())
}
pub fn set_paused(ctx: Context<AdminOnly>, paused: bool) -> Result<()> {
ctx.accounts.global_config.paused = paused;
emit!(PauseToggled {
admin: ctx.accounts.admin.key(),
paused,
timestamp: Clock::get()?.unix_timestamp,
});
Ok(())
}
pub fn queue_treasury_update(ctx: Context<AdminOnly>, new_treasury: Pubkey) -> Result<()> {
require!(
new_treasury != Pubkey::default(),
MemetrenchError::InvalidAddress
);
let eta = Clock::get()?
.unix_timestamp
.checked_add(MIN_TIMELOCK_SECONDS)
.ok_or(MemetrenchError::MathOverflow)?;
let cfg = &mut ctx.accounts.global_config;
cfg.pending_treasury = Some(new_treasury);
cfg.pending_treasury_eta = eta;
emit!(GovernanceQueued {
kind: "treasury".to_string(),
target: new_treasury,
eta,
});
Ok(())
}
pub fn execute_treasury_update(ctx: Context<AdminOnly>) -> Result<()> {
let cfg = &mut ctx.accounts.global_config;
let next = cfg
.pending_treasury
.ok_or(MemetrenchError::NoPendingUpdate)?;
require!(
Clock::get()?.unix_timestamp >= cfg.pending_treasury_eta,
MemetrenchError::TimelockNotElapsed
);
cfg.treasury = next;
cfg.pending_treasury = None;
cfg.pending_treasury_eta = 0;
Ok(())
}
pub fn queue_admin_transfer(ctx: Context<AdminOnly>, new_admin: Pubkey) -> Result<()> {
require!(
new_admin != Pubkey::default(),
MemetrenchError::InvalidAddress
);
let eta = Clock::get()?
.unix_timestamp
.checked_add(MIN_TIMELOCK_SECONDS)
.ok_or(MemetrenchError::MathOverflow)?;
let cfg = &mut ctx.accounts.global_config;
cfg.pending_admin = Some(new_admin);
cfg.pending_admin_eta = eta;
emit!(GovernanceQueued {
kind: "admin".to_string(),
target: new_admin,
eta,
});
Ok(())
}
pub fn execute_admin_transfer(ctx: Context<AdminOnly>) -> Result<()> {
let cfg = &mut ctx.accounts.global_config;
let next = cfg.pending_admin.ok_or(MemetrenchError::NoPendingUpdate)?;
require!(
Clock::get()?.unix_timestamp >= cfg.pending_admin_eta,
MemetrenchError::TimelockNotElapsed
);
cfg.admin = next;
cfg.pending_admin = None;
cfg.pending_admin_eta = 0;
Ok(())
}
pub fn link_referrer(ctx: Context<LinkReferrer>, upline: Pubkey) -> Result<()> {
let user_key = ctx.accounts.user.key();
require!(
upline != Pubkey::default() && upline != user_key,
MemetrenchError::InvalidReferralLoop
);
let profile = &mut ctx.accounts.referrer_profile;
require!(
profile.upline.is_none(),
MemetrenchError::ReferrerAlreadyLinked
);
if let Some(u1) = &ctx.accounts.upline_profile {
require!(u1.user == upline, MemetrenchError::ReferrerAccountMismatch);
if u1.upline == Some(user_key) {
return err!(MemetrenchError::InvalidReferralLoop);
}
if let Some(u2) = &ctx.accounts.grand_upline_profile {
if u1.upline == Some(u2.user) && u2.upline == Some(user_key) {
return err!(MemetrenchError::InvalidReferralLoop);
}
}
}
profile.user = user_key;
profile.upline = Some(upline);
profile.bump = ctx.bumps.referrer_profile;
emit!(ReferrerLinked { user: user_key, upline });
Ok(())
}
pub fn launch_club(ctx: Context<LaunchClub>, uri: String) -> Result<()> {
require!(
!ctx.accounts.global_config.paused,
MemetrenchError::ProtocolPaused
);
require!(uri.len() <= MAX_URI_LEN, MemetrenchError::UriTooLong);
let clock = Clock::get()?;
let mint_key = ctx.accounts.mint.key();
let pool_bump = ctx.bumps.club_pool;
let vault_bump = ctx.bumps.club_sol_vault;
system_program::transfer(
CpiContext::new(
ctx.accounts.system_program.to_account_info(),
SolTransfer {
from: ctx.accounts.creator.to_account_info(),
to: ctx.accounts.prize_vault.to_account_info(),
},
),
CREATOR_BOND_LAMPORTS,
)?;
let rent_min = Rent::get()?.minimum_balance(0);
if ctx.accounts.club_sol_vault.lamports() < rent_min {
let diff = rent_min.saturating_sub(ctx.accounts.club_sol_vault.lamports());
system_program::transfer(
CpiContext::new(
ctx.accounts.system_program.to_account_info(),
SolTransfer {
from: ctx.accounts.creator.to_account_info(),
to: ctx.accounts.club_sol_vault.to_account_info(),
},
),
diff,
)?;
}
let pool_seeds: &[&[u8]] = &[SEED_CLUB_POOL, mint_key.as_ref(), &[pool_bump]];
let signer_seeds = &[pool_seeds];
token::mint_to(
CpiContext::new_with_signer(
ctx.accounts.token_program.to_account_info(),
MintTo {
mint: ctx.accounts.mint.to_account_info(),
to: ctx.accounts.club_token_vault.to_account_info(),
authority: ctx.accounts.club_pool.to_account_info(),
},
signer_seeds,
),
TOKEN_TOTAL_SUPPLY,
)?;
token::set_authority(
CpiContext::new_with_signer(
ctx.accounts.token_program.to_account_info(),
SetAuthority {
current_authority: ctx.accounts.club_pool.to_account_info(),
account_or_mint: ctx.accounts.mint.to_account_info(),
},
signer_seeds,
),
AuthorityType::MintTokens,
None,
)?;
token::set_authority(
CpiContext::new_with_signer(
ctx.accounts.token_program.to_account_info(),
SetAuthority {
current_authority: ctx.accounts.club_pool.to_account_info(),
account_or_mint: ctx.accounts.mint.to_account_info(),
},
signer_seeds,
),
AuthorityType::FreezeAccount,
None,
)?;
ctx.accounts.mint.reload()?;
require!(
ctx.accounts.mint.supply == TOKEN_TOTAL_SUPPLY
&& ctx.accounts.mint.mint_authority.is_none()
&& ctx.accounts.mint.freeze_authority.is_none(),
MemetrenchError::InvalidMintState
);
let pool = &mut ctx.accounts.club_pool;
pool.mint = mint_key;
pool.creator = ctx.accounts.creator.key();
pool.sol_reserve_lamports = 0;
pool.token_reserve = TOKEN_TOTAL_SUPPLY;
pool.virtual_sol_reserves = INITIAL_VIRTUAL_SOL_RESERVES;
pool.virtual_token_reserves = INITIAL_VIRTUAL_TOKEN_RESERVES;
pool.cumulative_buy_volume_lamports = 0;
pool.launched_at = clock.unix_timestamp;
pool.deep_pool_active = false;
pool.creator_bond_lamports = CREATOR_BOND_LAMPORTS;
pool.creator_bond_forfeited = false;
pool.bump = pool_bump;
pool.vault_bump = vault_bump;
let cfg = &mut ctx.accounts.global_config;
cfg.total_clubs_launched = cfg
.total_clubs_launched
.checked_add(1)
.ok_or(MemetrenchError::MathOverflow)?;
assert_vault_solvency(
ctx.accounts.club_sol_vault.lamports(),
rent_min,
pool.sol_reserve_lamports,
)?;
emit!(ClubLaunched {
mint: mint_key,
creator: pool.creator,
club_pool: pool.key(),
launched_at: pool.launched_at,
uri,
});
Ok(())
}
pub fn buy_tokens(
ctx: Context<TradeTokens>,
sol_in: u64,
min_tokens_out: u64,
lock_mode_locked: bool,
) -> Result<()> {
require!(
!ctx.accounts.global_config.paused,
MemetrenchError::ProtocolPaused
);
require!(sol_in > 0, MemetrenchError::InvalidAmount);
let clock = Clock::get()?;
let is_creator = ctx.accounts.trader.key() == ctx.accounts.club_pool.creator;
if !is_creator {
let elapsed = clock
.unix_timestamp
.saturating_sub(ctx.accounts.club_pool.launched_at);
if elapsed < ANTI_SNIPE_WINDOW_SECONDS {
require!(
sol_in <= ANTI_SNIPE_MAX_BUY_LAMPORTS,
MemetrenchError::AntiSnipeCapExceeded
);
}
}
let total_fee = compute_bps(sol_in, BUY_FEE_BPS)?;
let net_sol_in = sol_in
.checked_sub(total_fee)
.ok_or(MemetrenchError::MathOverflow)?;
let trader_key = ctx.accounts.trader.key();
let (has_t1, has_t2, has_t3) = verify_referral_vaults(
ctx.program_id,
&trader_key,
&ctx.accounts.trader_referrer,
&ctx.accounts.t1_profile,
&ctx.accounts.t2_profile,
&ctx.accounts.t1_vault,
&ctx.accounts.t2_vault,
&ctx.accounts.t3_vault,
)?;
let split = split_fee(total_fee, has_t1, has_t2, has_t3)?;
let referral_total = split
.referral_t1_lamports
.checked_add(split.referral_t2_lamports)
.and_then(|v| v.checked_add(split.referral_t3_lamports))
.ok_or(MemetrenchError::MathOverflow)?;
let (tokens_out, new_v_sol, new_v_tok) = quote_buy_tokens(
ctx.accounts.club_pool.virtual_sol_reserves,
ctx.accounts.club_pool.virtual_token_reserves,
net_sol_in,
)?;
require!(tokens_out >= min_tokens_out, MemetrenchError::SlippageExceeded);
require!(
tokens_out <= ctx.accounts.club_pool.token_reserve,
MemetrenchError::InsufficientTokenReserve
);
system_program::transfer(
CpiContext::new(
ctx.accounts.system_program.to_account_info(),
SolTransfer {
from: ctx.accounts.trader.to_account_info(),
to: ctx.accounts.club_sol_vault.to_account_info(),
},
),
net_sol_in,
)?;
route_fee_from_signer(
&ctx.accounts.system_program,
&ctx.accounts.trader.to_account_info(),
&ctx.accounts.prize_vault.to_account_info(),
&ctx.accounts.platform_treasury.to_account_info(),
&ctx.accounts.club_creator.to_account_info(),
&ctx.accounts.referral_escrow.to_account_info(),
&split,
referral_total,
)?;
credit_referral_vaults(
&mut ctx.accounts.t1_vault,
&mut ctx.accounts.t2_vault,
&mut ctx.accounts.t3_vault,
&split,
)?;
let mint_key = ctx.accounts.club_pool.mint;
let pool_bump = ctx.accounts.club_pool.bump;
let pool_seeds: &[&[u8]] = &[SEED_CLUB_POOL, mint_key.as_ref(), &[pool_bump]];
let signer_seeds = &[pool_seeds];
token::transfer(
CpiContext::new_with_signer(
ctx.accounts.token_program.to_account_info(),
SplTransfer {
from: ctx.accounts.club_token_vault.to_account_info(),
to: ctx.accounts.trader_token_account.to_account_info(),
authority: ctx.accounts.club_pool.to_account_info(),
},
signer_seeds,
),
tokens_out,
)?;
let pool = &mut ctx.accounts.club_pool;
pool.sol_reserve_lamports = pool
.sol_reserve_lamports
.checked_add(net_sol_in)
.ok_or(MemetrenchError::MathOverflow)?;
pool.token_reserve = pool
.token_reserve
.checked_sub(tokens_out)
.ok_or(MemetrenchError::MathOverflow)?;
pool.virtual_sol_reserves = new_v_sol;
pool.virtual_token_reserves = new_v_tok;
pool.cumulative_buy_volume_lamports = pool
.cumulative_buy_volume_lamports
.checked_add(sol_in)
.ok_or(MemetrenchError::MathOverflow)?;
if pool.sol_reserve_lamports >= DEEP_POOL_TRIGGER_LAMPORTS {
pool.deep_pool_active = true;
}
let season = ctx.accounts.global_config.season_number;
let lock = &mut ctx.accounts.position_lock;
if lock.owner == Pubkey::default() {
lock.owner = ctx.accounts.trader.key();
lock.club_pool = pool.key();
lock.is_creator = is_creator;
lock.lock_season = season;
lock.lock_enabled = is_creator || lock_mode_locked;
lock.bump = ctx.bumps.position_lock;
} else if lock.lock_season != season {
lock.lock_season = season;
lock.season_bought_tokens = 0;
lock.season_sold_tokens = 0;
lock.installments_used = 0;
lock.last_installment_at = 0;
lock.season_volume_lamports = 0;
lock.lock_enabled = is_creator || lock_mode_locked;
} else if is_creator || lock_mode_locked {
lock.lock_enabled = true;
}
lock.season_bought_tokens = lock
.season_bought_tokens
.checked_add(tokens_out)
.ok_or(MemetrenchError::MathOverflow)?;
lock.season_volume_lamports = lock
.season_volume_lamports
.checked_add(sol_in)
.ok_or(MemetrenchError::MathOverflow)?;
let xp_gain = compute_xp(sol_in, lock.lock_enabled)?;
lock.xp_points = lock
.xp_points
.checked_add(xp_gain)
.ok_or(MemetrenchError::MathOverflow)?;
let cfg = &mut ctx.accounts.global_config;
cfg.total_fees_collected_lamports = cfg
.total_fees_collected_lamports
.checked_add(total_fee)
.ok_or(MemetrenchError::MathOverflow)?;
cfg.total_platform_fees_lamports = cfg
.total_platform_fees_lamports
.checked_add(split.platform_treasury_lamports)
.ok_or(MemetrenchError::MathOverflow)?;
cfg.total_prize_vault_inflows_lamports = cfg
.total_prize_vault_inflows_lamports
.checked_add(split.prize_vault_lamports)
.ok_or(MemetrenchError::MathOverflow)?;
cfg.total_referral_accrued_lamports = cfg
.total_referral_accrued_lamports
.checked_add(referral_total)
.ok_or(MemetrenchError::MathOverflow)?;
let rent_min = Rent::get()?.minimum_balance(0);
assert_vault_solvency(
ctx.accounts.club_sol_vault.lamports(),
rent_min,
pool.sol_reserve_lamports,
)?;
emit!(TradeEvent {
mint: mint_key,
trader: ctx.accounts.trader.key(),
is_buy: true,
sol_amount: sol_in,
token_amount: tokens_out,
fee_lamports: total_fee,
platform_fee_lamports: split.platform_treasury_lamports,
prize_vault_lamports: split.prize_vault_lamports,
deep_pool_active: pool.deep_pool_active,
timestamp: clock.unix_timestamp,
});
Ok(())
}
pub fn sell_tokens(
ctx: Context<TradeTokens>,
tokens_in: u64,
min_sol_out: u64,
) -> Result<()> {
require!(
!ctx.accounts.global_config.paused,
MemetrenchError::ProtocolPaused
);
require!(tokens_in > 0, MemetrenchError::InvalidAmount);
let clock = Clock::get()?;
let season = ctx.accounts.global_config.season_number;
let is_creator = ctx.accounts.trader.key() == ctx.accounts.club_pool.creator;
let lock = &mut ctx.accounts.position_lock;
let enforces_lock = lock.lock_season == season && (is_creator || lock.lock_enabled);
if enforces_lock && lock.season_bought_tokens > 0 {
require!(
lock.installments_used < INSTALLMENT_MAX_COUNT,
MemetrenchError::InstallmentCapReached
);
if lock.last_installment_at > 0 {
require!(
clock.unix_timestamp
>= lock
.last_installment_at
.saturating_add(INSTALLMENT_COOLDOWN_SECONDS),
MemetrenchError::InstallmentCooldownActive
);
}
let max_step = compute_bps(lock.season_bought_tokens, INSTALLMENT_STEP_BPS)?.max(1);
require!(
tokens_in <= max_step,
MemetrenchError::InstallmentStepExceeded
);
let max_season_sell = compute_bps(lock.season_bought_tokens, SEASON_SELL_CAP_BPS)?;
let next_sold = lock
.season_sold_tokens
.checked_add(tokens_in)
.ok_or(MemetrenchError::MathOverflow)?;
require!(
next_sold <= max_season_sell,
MemetrenchError::TokensVaultLocked
);
lock.season_sold_tokens = next_sold;
lock.installments_used = lock
.installments_used
.checked_add(1)
.ok_or(MemetrenchError::MathOverflow)?;
lock.last_installment_at = clock.unix_timestamp;
} else if is_creator && lock.season_bought_tokens > 0 && lock.lock_season == season {
return err!(MemetrenchError::TokensVaultLocked);
}
let (gross_sol_out, new_v_sol, new_v_tok) = quote_sell_sol(
ctx.accounts.club_pool.virtual_sol_reserves,
ctx.accounts.club_pool.virtual_token_reserves,
tokens_in,
)?;
let rent_min = Rent::get()?.minimum_balance(0);
let available_sol = ctx
.accounts
.club_sol_vault
.lamports()
.saturating_sub(rent_min);
require!(
gross_sol_out <= available_sol
&& gross_sol_out <= ctx.accounts.club_pool.sol_reserve_lamports,
MemetrenchError::InsufficientPoolLiquidity
);
let total_fee = compute_bps(gross_sol_out, SELL_FEE_BPS)?;
let net_sol_out = gross_sol_out
.checked_sub(total_fee)
.ok_or(MemetrenchError::MathOverflow)?;
require!(net_sol_out >= min_sol_out, MemetrenchError::SlippageExceeded);
let trader_key = ctx.accounts.trader.key();
let (has_t1, has_t2, has_t3) = verify_referral_vaults(
ctx.program_id,
&trader_key,
&ctx.accounts.trader_referrer,
&ctx.accounts.t1_profile,
&ctx.accounts.t2_profile,
&ctx.accounts.t1_vault,
&ctx.accounts.t2_vault,
&ctx.accounts.t3_vault,
)?;
let split = split_fee(total_fee, has_t1, has_t2, has_t3)?;
let referral_total = split
.referral_t1_lamports
.checked_add(split.referral_t2_lamports)
.and_then(|v| v.checked_add(split.referral_t3_lamports))
.ok_or(MemetrenchError::MathOverflow)?;
token::transfer(
CpiContext::new(
ctx.accounts.token_program.to_account_info(),
SplTransfer {
from: ctx.accounts.trader_token_account.to_account_info(),
to: ctx.accounts.club_token_vault.to_account_info(),
authority: ctx.accounts.trader.to_account_info(),
},
),
tokens_in,
)?;
let mint_key = ctx.accounts.club_pool.mint;
let vault_bump = ctx.accounts.club_pool.vault_bump;
let vault_seeds: &[&[u8]] = &[SEED_CLUB_SOL_VAULT, mint_key.as_ref(), &[vault_bump]];
let signer_seeds = &[vault_seeds];
transfer_from_pda(
&ctx.accounts.system_program,
&ctx.accounts.club_sol_vault.to_account_info(),
&ctx.accounts.trader.to_account_info(),
net_sol_out,
signer_seeds,
)?;
transfer_from_pda(
&ctx.accounts.system_program,
&ctx.accounts.club_sol_vault.to_account_info(),
&ctx.accounts.prize_vault.to_account_info(),
split.prize_vault_lamports,
signer_seeds,
)?;
transfer_from_pda(
&ctx.accounts.system_program,
&ctx.accounts.club_sol_vault.to_account_info(),
&ctx.accounts.platform_treasury.to_account_info(),
split.platform_treasury_lamports,
signer_seeds,
)?;
transfer_from_pda(
&ctx.accounts.system_program,
&ctx.accounts.club_sol_vault.to_account_info(),
&ctx.accounts.club_creator.to_account_info(),
split.creator_lamports,
signer_seeds,
)?;
transfer_from_pda(
&ctx.accounts.system_program,
&ctx.accounts.club_sol_vault.to_account_info(),
&ctx.accounts.referral_escrow.to_account_info(),
referral_total,
signer_seeds,
)?;
credit_referral_vaults(
&mut ctx.accounts.t1_vault,
&mut ctx.accounts.t2_vault,
&mut ctx.accounts.t3_vault,
&split,
)?;
let pool = &mut ctx.accounts.club_pool;
pool.sol_reserve_lamports = pool
.sol_reserve_lamports
.checked_sub(gross_sol_out)
.ok_or(MemetrenchError::MathOverflow)?;
pool.token_reserve = pool
.token_reserve
.checked_add(tokens_in)
.ok_or(MemetrenchError::MathOverflow)?;
pool.virtual_sol_reserves = new_v_sol;
pool.virtual_token_reserves = new_v_tok;
let cfg = &mut ctx.accounts.global_config;
cfg.total_fees_collected_lamports = cfg
.total_fees_collected_lamports
.checked_add(total_fee)
.ok_or(MemetrenchError::MathOverflow)?;
cfg.total_platform_fees_lamports = cfg
.total_platform_fees_lamports
.checked_add(split.platform_treasury_lamports)
.ok_or(MemetrenchError::MathOverflow)?;
cfg.total_prize_vault_inflows_lamports = cfg
.total_prize_vault_inflows_lamports
.checked_add(split.prize_vault_lamports)
.ok_or(MemetrenchError::MathOverflow)?;
cfg.total_referral_accrued_lamports = cfg
.total_referral_accrued_lamports
.checked_add(referral_total)
.ok_or(MemetrenchError::MathOverflow)?;
assert_vault_solvency(
ctx.accounts.club_sol_vault.lamports(),
rent_min,
pool.sol_reserve_lamports,
)?;
emit!(TradeEvent {
mint: mint_key,
trader: ctx.accounts.trader.key(),
is_buy: false,
sol_amount: gross_sol_out,
token_amount: tokens_in,
fee_lamports: total_fee,
platform_fee_lamports: split.platform_treasury_lamports,
prize_vault_lamports: split.prize_vault_lamports,
deep_pool_active: pool.deep_pool_active,
timestamp: clock.unix_timestamp,
});
Ok(())
}
pub fn rollover_season(ctx: Context<AdminOnly>) -> Result<()> {
let clock = Clock::get()?;
let cfg = &mut ctx.accounts.global_config;
cfg.season_number = cfg
.season_number
.checked_add(1)
.ok_or(MemetrenchError::MathOverflow)?;
cfg.season_ends_at = clock
.unix_timestamp
.checked_add(cfg.season_duration_seconds)
.ok_or(MemetrenchError::MathOverflow)?;
emit!(SeasonRolledOver {
season_number: cfg.season_number,
season_ends_at: cfg.season_ends_at,
});
Ok(())
}
pub fn disburse_season_prize(
ctx: Context<DisburseSeasonPrize>,
season_number: u64,
amount_lamports: u64,
) -> Result<()> {
require!(amount_lamports > 0, MemetrenchError::InvalidAmount);
require!(
season_number > 0 && season_number <= ctx.accounts.global_config.season_number,
MemetrenchError::InvalidSeason
);
let rent_min = Rent::get()?.minimum_balance(0);
let available = ctx
.accounts
.prize_vault
.lamports()
.saturating_sub(rent_min);
require!(
amount_lamports <= available,
MemetrenchError::InsufficientPoolLiquidity
);
let vault_bump = ctx.accounts.global_config.prize_vault_bump;
let seeds: &[&[u8]] = &[SEED_PRIZE_VAULT, &[vault_bump]];
let signer_seeds = &[seeds];
transfer_from_pda(
&ctx.accounts.system_program,
&ctx.accounts.prize_vault.to_account_info(),
&ctx.accounts.claimant.to_account_info(),
amount_lamports,
signer_seeds,
)?;
let claim = &mut ctx.accounts.claim_record;
claim.season_number = season_number;
claim.claimant = ctx.accounts.claimant.key();
claim.amount_lamports = amount_lamports;
claim.claimed_at = Clock::get()?.unix_timestamp;
claim.bump = ctx.bumps.claim_record;
emit!(PrizeDisbursed {
season_number,
claimant: claim.claimant,
amount_lamports,
});
Ok(())
}
pub fn initialize_referral_vault(ctx: Context<InitializeReferralVault>) -> Result<()> {
let vault = &mut ctx.accounts.referral_vault;
vault.owner = ctx.accounts.owner.key();
vault.claimable_lamports = 0;
vault.total_claimed_lamports = 0;
vault.bump = ctx.bumps.referral_vault;
Ok(())
}
pub fn claim_referral_rewards(ctx: Context<ClaimReferralRewards>) -> Result<()> {
let vault = &mut ctx.accounts.referral_vault;
let amount = vault.claimable_lamports;
require!(amount > 0, MemetrenchError::NothingToClaim);
let rent_min = Rent::get()?.minimum_balance(0);
let available = ctx
.accounts
.referral_escrow
.lamports()
.saturating_sub(rent_min);
require!(
amount <= available,
MemetrenchError::InsufficientPoolLiquidity
);
vault.claimable_lamports = 0;
vault.total_claimed_lamports = vault
.total_claimed_lamports
.checked_add(amount)
.ok_or(MemetrenchError::MathOverflow)?;
let escrow_bump = ctx.accounts.global_config.referral_escrow_bump;
let seeds: &[&[u8]] = &[SEED_REFERRAL_ESCROW, &[escrow_bump]];
let signer_seeds = &[seeds];
transfer_from_pda(
&ctx.accounts.system_program,
&ctx.accounts.referral_escrow.to_account_info(),
&ctx.accounts.owner.to_account_info(),
amount,
signer_seeds,
)?;
emit!(ReferralClaimed {
owner: ctx.accounts.owner.key(),
amount_lamports: amount,
timestamp: Clock::get()?.unix_timestamp,
});
Ok(())
}
}
#[allow(clippy::too_many_arguments)]
fn verify_referral_vaults<'info>(
program_id: &Pubkey,
trader_key: &Pubkey,
trader_referrer: &UncheckedAccount<'info>,
t1_profile: &Option<Box<Account<'info, ReferrerProfile>>>,
t2_profile: &Option<Box<Account<'info, ReferrerProfile>>>,
t1_vault: &Option<Box<Account<'info, ReferralVault>>>,
t2_vault: &Option<Box<Account<'info, ReferralVault>>>,
t3_vault: &Option<Box<Account<'info, ReferralVault>>>,
) -> Result<(bool, bool, bool)> {
let mut has_t1 = false;
let mut has_t2 = false;
let mut has_t3 = false;
if trader_referrer.owner != program_id || trader_referrer.data_is_empty() {
return Ok((false, false, false));
}
let mut ref_data: &[u8] = &trader_referrer.try_borrow_data()?;
let profile = ReferrerProfile::try_deserialize(&mut ref_data)
.map_err(|_| MemetrenchError::ReferrerAccountMismatch)?;
require!(
profile.user == *trader_key,
MemetrenchError::ReferrerAccountMismatch
);
if let Some(expected_t1) = profile.upline {
let v1 = t1_vault
.as_ref()
.ok_or(MemetrenchError::MissingReferralVault)?;
let (expected_v1_pda, _) =
Pubkey::find_program_address(&[SEED_REFERRAL_VAULT, expected_t1.as_ref()], program_id);
require!(
v1.key() == expected_v1_pda && v1.owner == expected_t1,
MemetrenchError::ReferralVaultOwnerMismatch
);
has_t1 = true;
if let Some(p1) = t1_profile {
let (expected_p1_pda, _) =
Pubkey::find_program_address(&[SEED_REFERRER, expected_t1.as_ref()], program_id);
require!(
p1.key() == expected_p1_pda && p1.user == expected_t1,
MemetrenchError::ReferrerAccountMismatch
);
if let Some(expected_t2) = p1.upline {
let v2 = t2_vault
.as_ref()
.ok_or(MemetrenchError::MissingReferralVault)?;
let (expected_v2_pda, _) = Pubkey::find_program_address(
&[SEED_REFERRAL_VAULT, expected_t2.as_ref()],
program_id,
);
require!(
v2.key() == expected_v2_pda && v2.owner == expected_t2,
MemetrenchError::ReferralVaultOwnerMismatch
);
has_t2 = true;
if let Some(p2) = t2_profile {
let (expected_p2_pda, _) = Pubkey::find_program_address(
&[SEED_REFERRER, expected_t2.as_ref()],
program_id,
);
require!(
p2.key() == expected_p2_pda && p2.user == expected_t2,
MemetrenchError::ReferrerAccountMismatch
);
if let Some(expected_t3) = p2.upline {
let v3 = t3_vault
.as_ref()
.ok_or(MemetrenchError::MissingReferralVault)?;
let (expected_v3_pda, _) = Pubkey::find_program_address(
&[SEED_REFERRAL_VAULT, expected_t3.as_ref()],
program_id,
);
require!(
v3.key() == expected_v3_pda && v3.owner == expected_t3,
MemetrenchError::ReferralVaultOwnerMismatch
);
has_t3 = true;
}
}
}
}
}
Ok((has_t1, has_t2, has_t3))
}
fn credit_referral_vaults<'info>(
t1_vault: &mut Option<Box<Account<'info, ReferralVault>>>,
t2_vault: &mut Option<Box<Account<'info, ReferralVault>>>,
t3_vault: &mut Option<Box<Account<'info, ReferralVault>>>,
split: &FeeSplit,
) -> Result<()> {
if split.referral_t1_lamports > 0 {
if let Some(v1) = t1_vault {
v1.claimable_lamports = v1
.claimable_lamports
.checked_add(split.referral_t1_lamports)
.ok_or(MemetrenchError::MathOverflow)?;
}
}
if split.referral_t2_lamports > 0 {
if let Some(v2) = t2_vault {
v2.claimable_lamports = v2
.claimable_lamports
.checked_add(split.referral_t2_lamports)
.ok_or(MemetrenchError::MathOverflow)?;
}
}
if split.referral_t3_lamports > 0 {
if let Some(v3) = t3_vault {
v3.claimable_lamports = v3
.claimable_lamports
.checked_add(split.referral_t3_lamports)
.ok_or(MemetrenchError::MathOverflow)?;
}
}
Ok(())
}
#[allow(clippy::too_many_arguments)]
fn route_fee_from_signer<'info>(
system_program: &Program<'info, System>,
payer: &AccountInfo<'info>,
prize_vault: &AccountInfo<'info>,
platform_treasury: &AccountInfo<'info>,
creator: &AccountInfo<'info>,
referral_escrow: &AccountInfo<'info>,
split: &FeeSplit,
referral_total: u64,
) -> Result<()> {
let mut send = |to: &AccountInfo<'info>, amount: u64| -> Result<()> {
if amount == 0 {
return Ok(());
}
system_program::transfer(
CpiContext::new(
system_program.to_account_info(),
SolTransfer {
from: payer.clone(),
to: to.clone(),
},
),
amount,
)
};
send(prize_vault, split.prize_vault_lamports)?;
send(platform_treasury, split.platform_treasury_lamports)?;
send(creator, split.creator_lamports)?;
send(referral_escrow, referral_total)?;
Ok(())
}
fn transfer_from_pda<'info>(
system_program: &Program<'info, System>,
from_pda: &AccountInfo<'info>,
to: &AccountInfo<'info>,
amount: u64,
signer_seeds: &[&[&[u8]]],
) -> Result<()> {
if amount == 0 {
return Ok(());
}
system_program::transfer(
CpiContext::new_with_signer(
system_program.to_account_info(),
SolTransfer {
from: from_pda.clone(),
to: to.clone(),
},
signer_seeds,
),
amount,
)
}
#[derive(Accounts)]
pub struct InitializeGlobal<'info> {
#[account(mut)]
pub admin: Signer<'info>,
#[account(
init,
payer = admin,
space = GlobalConfig::LEN,
seeds = [SEED_GLOBAL_CONFIG],
bump
)]
pub global_config: Box<Account<'info, GlobalConfig>>,
/// CHECK: Isolated System-owned PDA holding Top 10 Prize Vault + Creator Bonds
#[account(
mut,
seeds = [SEED_PRIZE_VAULT],
bump
)]
pub prize_vault: SystemAccount<'info>,
/// CHECK: Isolated System-owned PDA holding pull-based claimable referral rewards
#[account(
mut,
seeds = [SEED_REFERRAL_ESCROW],
bump
)]
pub referral_escrow: SystemAccount<'info>,
pub system_program: Program<'info, System>,
}
#[derive(Accounts)]
pub struct AdminOnly<'info> {
#[account(
constraint = admin.key() == global_config.admin @ MemetrenchError::Unauthorized
)]
pub admin: Signer<'info>,
#[account(
mut,
seeds = [SEED_GLOBAL_CONFIG],
bump = global_config.bump
)]
pub global_config: Box<Account<'info, GlobalConfig>>,
}
#[derive(Accounts)]
pub struct LinkReferrer<'info> {
#[account(mut)]
pub user: Signer<'info>,
#[account(
init_if_needed,
payer = user,
space = ReferrerProfile::LEN,
seeds = [SEED_REFERRER, user.key().as_ref()],
bump
)]
pub referrer_profile: Box<Account<'info, ReferrerProfile>>,
pub upline_profile: Option<Box<Account<'info, ReferrerProfile>>>,
pub grand_upline_profile: Option<Box<Account<'info, ReferrerProfile>>>,
pub system_program: Program<'info, System>,
}
#[derive(Accounts)]
pub struct LaunchClub<'info> {
#[account(mut)]
pub creator: Signer<'info>,
#[account(
mut,
seeds = [SEED_GLOBAL_CONFIG],
bump = global_config.bump
)]
pub global_config: Box<Account<'info, GlobalConfig>>,
/// CHECK: Isolated Prize Vault PDA receiving the 0.5 SOL creator bond
#[account(
mut,
seeds = [SEED_PRIZE_VAULT],
bump = global_config.prize_vault_bump
)]
pub prize_vault: SystemAccount<'info>,
#[account(
init,
payer = creator,
mint::decimals = TOKEN_DECIMALS,
mint::authority = club_pool,
mint::freeze_authority = club_pool,
)]
pub mint: Box<Account<'info, Mint>>,
#[account(
init,
payer = creator,
space = ClubPool::LEN,
seeds = [SEED_CLUB_POOL, mint.key().as_ref()],
bump
)]
pub club_pool: Box<Account<'info, ClubPool>>,
/// CHECK: Isolated per-club System-owned SOL Vault PDA
#[account(
mut,
seeds = [SEED_CLUB_SOL_VAULT, mint.key().as_ref()],
bump
)]
pub club_sol_vault: SystemAccount<'info>,
#[account(
init,
payer = creator,
associated_token::mint = mint,
associated_token::authority = club_pool
)]
pub club_token_vault: Box<Account<'info, TokenAccount>>,
pub token_program: Program<'info, Token>,
pub associated_token_program: Program<'info, AssociatedToken>,
pub system_program: Program<'info, System>,
}
#[derive(Accounts)]
pub struct TradeTokens<'info> {
#[account(mut)]
pub trader: Signer<'info>,
#[account(
mut,
seeds = [SEED_GLOBAL_CONFIG],
bump = global_config.bump
)]
pub global_config: Box<Account<'info, GlobalConfig>>,
/// CHECK: Validated strictly against global_config.treasury
#[account(
mut,
constraint = platform_treasury.key() == global_config.treasury @ MemetrenchError::TreasuryAccountMismatch
)]
pub platform_treasury: UncheckedAccount<'info>,
/// CHECK: Isolated Prize Vault PDA
#[account(
mut,
seeds = [SEED_PRIZE_VAULT],
bump = global_config.prize_vault_bump
)]
pub prize_vault: SystemAccount<'info>,
#[account(
mut,
seeds = [SEED_CLUB_POOL, club_pool.mint.as_ref()],
bump = club_pool.bump
)]
pub club_pool: Box<Account<'info, ClubPool>>,
/// CHECK: Validated strictly against club_pool.creator
#[account(
mut,
constraint = club_creator.key() == club_pool.creator @ MemetrenchError::CreatorAccountMismatch
)]
pub club_creator: UncheckedAccount<'info>,
/// CHECK: Isolated per-club SOL Vault PDA
#[account(
mut,
seeds = [SEED_CLUB_SOL_VAULT, club_pool.mint.as_ref()],
bump = club_pool.vault_bump
)]
pub club_sol_vault: SystemAccount<'info>,
#[account(
mut,
associated_token::mint = mint,
associated_token::authority = club_pool
)]
pub club_token_vault: Box<Account<'info, TokenAccount>>,
#[account(constraint = mint.key() == club_pool.mint @ MemetrenchError::InvalidMintState)]
pub mint: Box<Account<'info, Mint>>,
#[account(
init_if_needed,
payer = trader,
associated_token::mint = mint,
associated_token::authority = trader
)]
pub trader_token_account: Box<Account<'info, TokenAccount>>,
#[account(
init_if_needed,
payer = trader,
space = PositionLock::LEN,
seeds = [SEED_POSITION_LOCK, club_pool.key().as_ref(), trader.key().as_ref()],
bump
)]
pub position_lock: Box<Account<'info, PositionLock>>,
/// CHECK: Isolated pull-based Referral Escrow PDA
#[account(
mut,
seeds = [SEED_REFERRAL_ESCROW],
bump = global_config.referral_escrow_bump
)]
pub referral_escrow: SystemAccount<'info>,
/// CHECK: Always pinned to the trader's canonical ReferrerProfile PDA so linked traders
#[account(
seeds = [SEED_REFERRER, trader.key().as_ref()],
bump
)]
pub trader_referrer: UncheckedAccount<'info>,
pub t1_profile: Option<Box<Account<'info, ReferrerProfile>>>,
pub t2_profile: Option<Box<Account<'info, ReferrerProfile>>>,
#[account(mut)]
pub t1_vault: Option<Box<Account<'info, ReferralVault>>>,
#[account(mut)]
pub t2_vault: Option<Box<Account<'info, ReferralVault>>>,
#[account(mut)]
pub t3_vault: Option<Box<Account<'info, ReferralVault>>>,
pub token_program: Program<'info, Token>,
pub associated_token_program: Program<'info, AssociatedToken>,
pub system_program: Program<'info, System>,
}
#[derive(Accounts)]
#[instruction(season_number: u64)]
pub struct DisburseSeasonPrize<'info> {
#[account(
mut,
constraint = admin.key() == global_config.admin @ MemetrenchError::Unauthorized
)]
pub admin: Signer<'info>,
#[account(
seeds = [SEED_GLOBAL_CONFIG],
bump = global_config.bump
)]
pub global_config: Box<Account<'info, GlobalConfig>>,
/// CHECK: Isolated Prize Vault PDA
#[account(
mut,
seeds = [SEED_PRIZE_VAULT],
bump = global_config.prize_vault_bump
)]
pub prize_vault: SystemAccount<'info>,
/// CHECK: Finalized Top 10 winner receiving the payout
#[account(mut)]
pub claimant: UncheckedAccount<'info>,
#[account(
init,
payer = admin,
space = PrizeClaimRecord::LEN,
seeds = [SEED_PRIZE_CLAIM, &season_number.to_le_bytes(), claimant.key().as_ref()],
bump
)]
pub claim_record: Box<Account<'info, PrizeClaimRecord>>,
pub system_program: Program<'info, System>,
}
#[event]
pub struct GlobalInitialized {
pub admin: Pubkey,
pub treasury: Pubkey,
pub season_number: u64,
pub season_ends_at: i64,
}
#[event]
pub struct PauseToggled {
pub admin: Pubkey,
pub paused: bool,
pub timestamp: i64,
}
#[event]
pub struct GovernanceQueued {
pub kind: String,
pub target: Pubkey,
pub eta: i64,
}
#[event]
pub struct ReferrerLinked {
pub user: Pubkey,
pub upline: Pubkey,
}
#[event]
pub struct ClubLaunched {
pub mint: Pubkey,
pub creator: Pubkey,
pub club_pool: Pubkey,
pub launched_at: i64,
pub uri: String,
}
#[event]
pub struct TradeEvent {
pub mint: Pubkey,
pub trader: Pubkey,
pub is_buy: bool,
pub sol_amount: u64,
pub token_amount: u64,
pub fee_lamports: u64,
pub platform_fee_lamports: u64,
pub prize_vault_lamports: u64,
pub deep_pool_active: bool,
pub timestamp: i64,
}
#[event]
pub struct SeasonRolledOver {
pub season_number: u64,
pub season_ends_at: i64,
}
#[derive(Accounts)]
pub struct InitializeReferralVault<'info> {
#[account(mut)]
pub owner: Signer<'info>,
#[account(
init,
payer = owner,
space = ReferralVault::LEN,
seeds = [SEED_REFERRAL_VAULT, owner.key().as_ref()],
bump
)]
pub referral_vault: Box<Account<'info, ReferralVault>>,
pub system_program: Program<'info, System>,
}
#[derive(Accounts)]
pub struct ClaimReferralRewards<'info> {
#[account(mut)]
pub owner: Signer<'info>,
#[account(
seeds = [SEED_GLOBAL_CONFIG],
bump = global_config.bump
)]
pub global_config: Box<Account<'info, GlobalConfig>>,
/// CHECK: Isolated pull-based Referral Escrow PDA
#[account(
mut,
seeds = [SEED_REFERRAL_ESCROW],
bump = global_config.referral_escrow_bump
)]
pub referral_escrow: SystemAccount<'info>,
#[account(
mut,
seeds = [SEED_REFERRAL_VAULT, owner.key().as_ref()],
bump = referral_vault.bump,
constraint = referral_vault.owner == owner.key() @ MemetrenchError::ReferralVaultOwnerMismatch
)]
pub referral_vault: Box<Account<'info, ReferralVault>>,
pub system_program: Program<'info, System>,
}
#[event]
pub struct PrizeDisbursed {
pub season_number: u64,
pub claimant: Pubkey,
pub amount_lamports: u64,
}
#[event]
pub struct ReferralClaimed {
pub owner: Pubkey,
pub amount_lamports: u64,
pub timestamp: i64,
}
