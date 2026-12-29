use anchor_lang::prelude::*;
use crate::constants::*;
use crate::errors::MemetrenchError;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeeSplit {
pub prize_vault_lamports: u64,
pub referral_t1_lamports: u64,
pub referral_t2_lamports: u64,
pub referral_t3_lamports: u64,
pub creator_lamports: u64,
pub platform_treasury_lamports: u64,
}
impl FeeSplit {
pub fn total(&self) -> Option<u64> {
self.prize_vault_lamports
.checked_add(self.referral_t1_lamports)?
.checked_add(self.referral_t2_lamports)?
.checked_add(self.referral_t3_lamports)?
.checked_add(self.creator_lamports)?
.checked_add(self.platform_treasury_lamports)
}
}
pub fn compute_bps(amount: u64, bps: u128) -> Result<u64> {
let val = (amount as u128)
.checked_mul(bps)
.ok_or(MemetrenchError::MathOverflow)?
.checked_div(BPS_DENOMINATOR)
.ok_or(MemetrenchError::MathOverflow)?;
u64::try_from(val).map_err(|_| MemetrenchError::MathOverflow.into())
}
pub fn split_fee(
total_fee: u64,
has_t1: bool,
has_t2: bool,
has_t3: bool,
) -> Result<FeeSplit> {
let platform = compute_bps(total_fee, FEE_PLATFORM_BPS)?;
let creator = compute_bps(total_fee, FEE_CREATOR_BPS)?;
let t1 = if has_t1 {
compute_bps(total_fee, FEE_REFERRAL_T1_BPS)?
} else {
0
};
let t2 = if has_t2 {
compute_bps(total_fee, FEE_REFERRAL_T2_BPS)?
} else {
0
};
let t3 = if has_t3 {
compute_bps(total_fee, FEE_REFERRAL_T3_BPS)?
} else {
0
};
let allocated_others = platform
.checked_add(creator)
.and_then(|v| v.checked_add(t1))
.and_then(|v| v.checked_add(t2))
.and_then(|v| v.checked_add(t3))
.ok_or(MemetrenchError::MathOverflow)?;
let prize_vault = total_fee
.checked_sub(allocated_others)
.ok_or(MemetrenchError::MathOverflow)?;
Ok(FeeSplit {
prize_vault_lamports: prize_vault,
referral_t1_lamports: t1,
referral_t2_lamports: t2,
referral_t3_lamports: t3,
creator_lamports: creator,
platform_treasury_lamports: platform,
})
}
pub fn quote_buy_tokens(
v_sol: u128,
v_tok: u128,
net_sol_in: u64,
) -> Result<(u64, u128, u128)> {
require!(net_sol_in > 0, MemetrenchError::InvalidAmount);
require!(v_sol > 0 && v_tok > 0, MemetrenchError::MathOverflow);
let k = v_sol
.checked_mul(v_tok)
.ok_or(MemetrenchError::MathOverflow)?;
let new_v_sol = v_sol
.checked_add(net_sol_in as u128)
.ok_or(MemetrenchError::MathOverflow)?;
let quotient = k
.checked_div(new_v_sol)
.ok_or(MemetrenchError::MathOverflow)?;
let remainder = k
.checked_rem(new_v_sol)
.ok_or(MemetrenchError::MathOverflow)?;
let new_v_tok = if remainder > 0 {
quotient
.checked_add(1)
.ok_or(MemetrenchError::MathOverflow)?
} else {
quotient
};
let tokens_out_u128 = v_tok
.checked_sub(new_v_tok)
.ok_or(MemetrenchError::MathOverflow)?;
let tokens_out =
u64::try_from(tokens_out_u128).map_err(|_| MemetrenchError::MathOverflow)?;
require!(tokens_out > 0, MemetrenchError::InvalidAmount);
Ok((tokens_out, new_v_sol, new_v_tok))
}
pub fn quote_sell_sol(
v_sol: u128,
v_tok: u128,
tokens_in: u64,
) -> Result<(u64, u128, u128)> {
require!(tokens_in > 0, MemetrenchError::InvalidAmount);
require!(v_sol > 0 && v_tok > 0, MemetrenchError::MathOverflow);
let k = v_sol
.checked_mul(v_tok)
.ok_or(MemetrenchError::MathOverflow)?;
let new_v_tok = v_tok
.checked_add(tokens_in as u128)
.ok_or(MemetrenchError::MathOverflow)?;
let quotient = k
.checked_div(new_v_tok)
.ok_or(MemetrenchError::MathOverflow)?;
let remainder = k
.checked_rem(new_v_tok)
.ok_or(MemetrenchError::MathOverflow)?;
let new_v_sol = if remainder > 0 {
quotient
.checked_add(1)
.ok_or(MemetrenchError::MathOverflow)?
} else {
quotient
};
let gross_sol_out_u128 = v_sol
.checked_sub(new_v_sol)
.ok_or(MemetrenchError::MathOverflow)?;
let gross_sol_out =
u64::try_from(gross_sol_out_u128).map_err(|_| MemetrenchError::MathOverflow)?;
require!(gross_sol_out > 0, MemetrenchError::InvalidAmount);
Ok((gross_sol_out, new_v_sol, new_v_tok))
}
pub fn assert_vault_solvency(
vault_lamports: u64,
rent_exempt_min: u64,
tracked_reserve_lamports: u64,
) -> Result<()> {
let required = rent_exempt_min
.checked_add(tracked_reserve_lamports)
.ok_or(MemetrenchError::MathOverflow)?;
require!(
vault_lamports >= required,
MemetrenchError::SolvencyInvariantViolated
);
Ok(())
}
pub fn compute_xp(volume_lamports: u64, lock_enabled: bool) -> Result<u64> {
let base_xp = volume_lamports
.checked_div(10_000_000)
.unwrap_or(0);
if !lock_enabled {
return Ok(base_xp);
}
let boosted = (base_xp as u128)
.checked_mul(LOCKED_XP_NUMERATOR)
.ok_or(MemetrenchError::MathOverflow)?
.checked_div(LOCKED_XP_DENOMINATOR)
.ok_or(MemetrenchError::MathOverflow)?;
u64::try_from(boosted).map_err(|_| MemetrenchError::MathOverflow.into())
}
