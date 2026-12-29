use anchor_lang::prelude::*;

use crate::constants::*;
use crate::errors::MemetrenchError;

/// Exact deterministic split of a collected trading fee.
/// Invariant: prize_vault + referral_t1 + referral_t2 + referral_t3 + creator + platform_treasury == total_fee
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

/// Computes `amount * bps / 10_000` with checked u128 intermediates.
pub fn compute_bps(amount: u64, bps: u128) -> Result<u64> {
    let val = (amount as u128)
        .checked_mul(bps)
        .ok_or(MemetrenchError::MathOverflow)?
        .checked_div(BPS_DENOMINATOR)
        .ok_or(MemetrenchError::MathOverflow)?;
    u64::try_from(val).map_err(|_| MemetrenchError::MathOverflow.into())
}

/// Computes scaled spot price (`v_sol * PRICE_SCALE / v_tok`) for circuit-breaker checks.
pub fn compute_spot_price_scaled(v_sol: u128, v_tok: u128) -> Result<u128> {
    require!(v_tok > 0, MemetrenchError::MathOverflow);
    v_sol
        .checked_mul(PRICE_SCALE)
        .ok_or(MemetrenchError::MathOverflow)?
        .checked_div(v_tok)
        .ok_or(MemetrenchError::MathOverflow.into())
}

/// Returns true if price dropped by strictly more than 35% from the rolling 1-hour peak.
pub fn is_circuit_breaker_triggered(peak_price_scaled: u128, current_price_scaled: u128) -> bool {
    if peak_price_scaled == 0 || current_price_scaled >= peak_price_scaled {
        return false;
    }
    let drop = peak_price_scaled.saturating_sub(current_price_scaled);
    drop.saturating_mul(BPS_DENOMINATOR) > peak_price_scaled.saturating_mul(UNLOCK_CIRCUIT_BREAKER_DROP_BPS)
}

/// Deterministic 0..12h stagger offset per `(owner, club_pool)` pair.
/// Desynchronizes post-season unlocks without relying on a manipulable oracle.
pub fn compute_unlock_stagger_seconds(owner: &[u8; 32], club_pool: &[u8; 32]) -> i64 {
    let mut hash: u64 = 14695981039346656037; // FNV-1a offset basis
    for b in owner.iter().chain(club_pool.iter()) {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    (hash % (POST_SEASON_MAX_STAGGER_SECONDS as u64)) as i64
}

/// Computes `(allowed_sell_bps, in_unlock_window)` for a given lock tier and clock timestamp.
///
/// - `LOCK_MODE_UNLOCKED (0)`: 10,000 bps (100%) anytime, never in unlock window.
/// - Active season (`season_ended_at` is `None` or `now < ended`):
///     - `LOCK_MODE_BALANCED (1)`: 5,000 bps (50%)
///     - `LOCK_MODE_LOCKED (2)`:   3,000 bps (30%)
/// - Post-season (`now >= ended`):
///     - Before `ended + 48h + stagger`: base bps only, `in_unlock_window = true`
///     - After `ended + 48h + stagger`: +10% (1,000 bps) per 24h day up to 10,000 bps
///     - `in_unlock_window` remains true until `unlock_start + 7 days` completes
pub fn compute_sellable_budget_bps(
    lock_mode: u8,
    now: i64,
    season_ended_at: Option<i64>,
    stagger_seconds: i64,
) -> (u128, bool) {
    if lock_mode == LOCK_MODE_UNLOCKED {
        return (BPS_DENOMINATOR, false);
    }

    let base_bps = if lock_mode == LOCK_MODE_BALANCED {
        BALANCED_SELL_CAP_BPS
    } else {
        SEASON_SELL_CAP_BPS
    };

    let Some(ended_at) = season_ended_at else {
        return (base_bps, false);
    };
    if now < ended_at {
        return (base_bps, false);
    }

    let safe_stagger = stagger_seconds.clamp(0, POST_SEASON_MAX_STAGGER_SECONDS);
    let unlock_start = ended_at
        .saturating_add(POST_SEASON_TIMELOCK_SECONDS)
        .saturating_add(safe_stagger);
    let unlock_end = unlock_start.saturating_add(POST_SEASON_UNLOCK_DAYS.saturating_mul(86_400));

    if now < unlock_start {
        return (base_bps, true);
    }

    let elapsed = now.saturating_sub(unlock_start);
    let days_released = (elapsed / 86_400).saturating_add(1).max(0) as u128;
    let extra_bps = days_released.saturating_mul(POST_SEASON_DAILY_RELEASE_BPS);
    let total_bps = base_bps.saturating_add(extra_bps).min(BPS_DENOMINATOR);
    let in_unlock_window = now < unlock_end;

    (total_bps, in_unlock_window)
}

/// Splits `total_fee` using exact integer math.
/// - Platform Treasury ALWAYS receives its full 40% (`4,000 bps`).
/// - Any unlinked referral tier rolls automatically into the Prize Vault PDA.
/// - Any 1-4 lamport integer rounding remainder lands in the Prize Vault PDA.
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

/// Constant-product quote for BUY:
/// Rounds down `tokens_out` in favor of pool solvency.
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

    // Round UP new_v_tok so tokens_out rounds DOWN (pool-protective)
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

/// Constant-product quote for SELL:
/// Rounds down `gross_sol_out` in favor of pool solvency.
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

    // Round UP new_v_sol so gross_sol_out rounds DOWN (pool-protective)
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

/// Validates vault solvency: physical lamports must ALWAYS cover rent exemption + tracked pool reserve.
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

/// Computes Season XP points awarded for a trade:
/// - `LOCK_MODE_UNLOCKED (0)`: 1.00x
/// - `LOCK_MODE_BALANCED (1)`: 1.25x
/// - `LOCK_MODE_LOCKED   (2)`: 1.50x
pub fn compute_xp_for_mode(volume_lamports: u64, lock_mode: u8) -> Result<u64> {
    let base_xp = volume_lamports
        .checked_div(10_000_000) // 1 XP per 0.01 SOL traded
        .unwrap_or(0);
    let numerator = match lock_mode {
        LOCK_MODE_LOCKED => LOCKED_XP_NUMERATOR,
        LOCK_MODE_BALANCED => BALANCED_XP_NUMERATOR,
        _ => return Ok(base_xp),
    };
    let boosted = (base_xp as u128)
        .checked_mul(numerator)
        .ok_or(MemetrenchError::MathOverflow)?
        .checked_div(XP_DENOMINATOR)
        .ok_or(MemetrenchError::MathOverflow)?;
    u64::try_from(boosted).map_err(|_| MemetrenchError::MathOverflow.into())
}

/// Convenience helper mirroring legacy boolean call sites.
pub fn compute_xp(volume_lamports: u64, lock_enabled: bool) -> Result<u64> {
    compute_xp_for_mode(
        volume_lamports,
        if lock_enabled {
            LOCK_MODE_LOCKED
        } else {
            LOCK_MODE_UNLOCKED
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fee_split_exact_sum_all_tiers() {
        for fee in [1u64, 7, 99, 10_000, 1_000_000, 100_000_000, 999_999_999] {
            let split = split_fee(fee, true, true, true).unwrap();
            assert_eq!(split.total().unwrap(), fee);
            assert_eq!(
                split.platform_treasury_lamports,
                (fee as u128 * 4_000 / 10_000) as u64
            );
            assert!(split.prize_vault_lamports >= (fee as u128 * 5_000 / 10_000) as u64);
        }
    }

    #[test]
    fn fee_split_missing_upline_rolls_to_vault_platform_full_40() {
        let fee = 10_000u64;
        let split = split_fee(fee, true, false, false).unwrap();
        assert_eq!(split.total().unwrap(), fee);
        assert_eq!(split.platform_treasury_lamports, 4_000);
        assert_eq!(split.creator_lamports, 50);
        assert_eq!(split.referral_t1_lamports, 500);
        assert_eq!(split.referral_t2_lamports, 0);
        assert_eq!(split.referral_t3_lamports, 0);
        assert_eq!(split.prize_vault_lamports, 5_450);
    }

    #[test]
    fn constant_product_buy_sell_never_extracts_extra_sol() {
        let v_sol = INITIAL_VIRTUAL_SOL_RESERVES;
        let v_tok = INITIAL_VIRTUAL_TOKEN_RESERVES;
        let sol_in = 2_000_000_000u64; // 2 SOL

        let (tokens_out, v_sol_after_buy, v_tok_after_buy) =
            quote_buy_tokens(v_sol, v_tok, sol_in).unwrap();
        assert!(tokens_out > 0);
        assert!(v_sol_after_buy * v_tok_after_buy >= v_sol * v_tok);

        let (sol_out, v_sol_after_sell, v_tok_after_sell) =
            quote_sell_sol(v_sol_after_buy, v_tok_after_buy, tokens_out).unwrap();
        assert!(sol_out <= sol_in);
        assert!(v_sol_after_sell * v_tok_after_sell >= v_sol_after_buy * v_tok_after_buy);
    }

    #[test]
    fn vault_solvency_catches_shortfall() {
        assert!(assert_vault_solvency(1000, 200, 800).is_ok());
        assert!(assert_vault_solvency(999, 200, 800).is_err());
    }

    #[test]
    fn three_tier_xp_multipliers() {
        assert_eq!(compute_xp_for_mode(1_000_000_000, LOCK_MODE_UNLOCKED).unwrap(), 100);
        assert_eq!(compute_xp_for_mode(1_000_000_000, LOCK_MODE_BALANCED).unwrap(), 125);
        assert_eq!(compute_xp_for_mode(1_000_000_000, LOCK_MODE_LOCKED).unwrap(), 150);
        assert_eq!(compute_xp(1_000_000_000, true).unwrap(), 150);
    }

    #[test]
    fn post_season_staggered_unlock_schedule() {
        let ended = 1_000_000i64;
        let stagger = 3_600i64; // +1h offset
        // In-season
        assert_eq!(compute_sellable_budget_bps(LOCK_MODE_LOCKED, ended - 10, Some(ended), stagger), (3_000, false));
        assert_eq!(compute_sellable_budget_bps(LOCK_MODE_BALANCED, ended - 10, Some(ended), stagger), (5_000, false));
        assert_eq!(compute_sellable_budget_bps(LOCK_MODE_UNLOCKED, ended + 100, Some(ended), stagger), (10_000, false));
        // During 48h timelock + stagger
        assert_eq!(compute_sellable_budget_bps(LOCK_MODE_LOCKED, ended + 48 * 3_600 + 3_599, Some(ended), stagger), (3_000, true));
        // First day unlocked (+10%)
        let unlock_start = ended + 48 * 3_600 + stagger;
        assert_eq!(compute_sellable_budget_bps(LOCK_MODE_LOCKED, unlock_start, Some(ended), stagger), (4_000, true));
        assert_eq!(compute_sellable_budget_bps(LOCK_MODE_BALANCED, unlock_start, Some(ended), stagger), (6_000, true));
        // Day 7 -> 100% released, still inside 7-day throttle until unlock_end
        assert_eq!(compute_sellable_budget_bps(LOCK_MODE_LOCKED, unlock_start + 6 * 86_400, Some(ended), stagger), (10_000, true));
        // After unlock window completes
        assert_eq!(compute_sellable_budget_bps(LOCK_MODE_LOCKED, unlock_start + 7 * 86_400, Some(ended), stagger), (10_000, false));
    }

    #[test]
    fn unlock_stagger_is_deterministic_and_bounded() {
        let a = [1u8; 32];
        let b = [2u8; 32];
        let s1 = compute_unlock_stagger_seconds(&a, &b);
        let s2 = compute_unlock_stagger_seconds(&a, &b);
        assert_eq!(s1, s2);
        assert!((0..POST_SEASON_MAX_STAGGER_SECONDS).contains(&s1));
    }

    #[test]
    fn circuit_breaker_triggers_only_above_35_pct_drop() {
        assert!(!is_circuit_breaker_triggered(1_000, 650)); // exact 35% drop does not trip
        assert!(is_circuit_breaker_triggered(1_000, 649)); // >35% trips pause
        assert!(!is_circuit_breaker_triggered(1_000, 1_200)); // pump never trips
    }
}
