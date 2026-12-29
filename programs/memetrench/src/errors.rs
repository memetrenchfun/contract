use anchor_lang::prelude::*;

#[error_code]
pub enum MemetrenchError {
    #[msg("Protocol is currently paused for emergency maintenance.")]
    ProtocolPaused,
    #[msg("Unauthorized caller.")]
    Unauthorized,
    #[msg("Invalid treasury or wallet address.")]
    InvalidAddress,
    #[msg("Arithmetic overflow or underflow detected.")]
    MathOverflow,
    #[msg("Amount must be greater than zero.")]
    InvalidAmount,
    #[msg("Slippage tolerance exceeded.")]
    SlippageExceeded,
    #[msg("Anti-snipe guard: non-creator buys capped at 2.5 SOL during first 5 minutes.")]
    AntiSnipeCapExceeded,
    #[msg("Creator initial buy is capped at 10% of total supply during launch window.")]
    CreatorInitialBuyCapExceeded,
    #[msg("Vault solvency invariant violated.")]
    SolvencyInvariantViolated,
    #[msg("Insufficient SOL liquidity in club pool vault.")]
    InsufficientPoolLiquidity,
    #[msg("Insufficient token balance in club token vault.")]
    InsufficientTokenReserve,
    #[msg("Invalid lock mode. Use 0 (Unlocked), 1 (50/50 Balanced), or 2 (30/70 Locked).")]
    InvalidLockMode,
    #[msg("Tokens are locked in the Season Vault under your active lock tier.")]
    TokensVaultLocked,
    #[msg("Single sell exceeds the per-transaction cap (10% in-season, 5% during unlock).")]
    InstallmentStepExceeded,
    #[msg("Season running sell budget reached (30% for 30/70 lock, 50% for 50/50 lock).")]
    InstallmentCapReached,
    #[msg("Sell cooldown active (10 min in-season, 30 min during post-season unlock).")]
    InstallmentCooldownActive,
    #[msg("Post-season 48h timelock + stagger window is still active for locked tokens.")]
    PostSeasonTimelockActive,
    #[msg("Unlock circuit breaker active: >35% price drop in 1h paused locked unlocks for 24h.")]
    UnlockCircuitBreakerActive,
    #[msg("Referrer already linked and cannot be reassigned.")]
    ReferrerAlreadyLinked,
    #[msg("Self-referral or circular referral loop detected.")]
    InvalidReferralLoop,
    #[msg("Provided referrer account does not match the linked ReferrerProfile.")]
    ReferrerAccountMismatch,
    #[msg("Provided creator account does not match the club creator.")]
    CreatorAccountMismatch,
    #[msg("Provided treasury account does not match global_config.treasury.")]
    TreasuryAccountMismatch,
    #[msg("Timelock has not elapsed yet.")]
    TimelockNotElapsed,
    #[msg("No pending governance update is queued.")]
    NoPendingUpdate,
    #[msg("Invalid season number.")]
    InvalidSeason,
    #[msg("Season duration must be at least 1 hour.")]
    InvalidSeasonDuration,
    #[msg("Mint supply or authority verification failed.")]
    InvalidMintState,
    #[msg("Metadata URI exceeds maximum allowed length.")]
    UriTooLong,
    #[msg("No claimable referral rewards available yet.")]
    NothingToClaim,
    #[msg("Referral vault does not match the linked referrer owner.")]
    ReferralVaultOwnerMismatch,
    #[msg("Linked referrer requires passing the corresponding ReferralVault PDA.")]
    MissingReferralVault,
}
