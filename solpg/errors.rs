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
#[msg("Vault solvency invariant violated.")]
SolvencyInvariantViolated,
#[msg("Insufficient SOL liquidity in club pool vault.")]
InsufficientPoolLiquidity,
#[msg("Insufficient token balance in club token vault.")]
InsufficientTokenReserve,
#[msg("70% of tokens are locked in the Season Vault until season end.")]
TokensVaultLocked,
#[msg("Single sell exceeds the 10% installment limit.")]
InstallmentStepExceeded,
#[msg("Maximum of 3 season installments already used.")]
InstallmentCapReached,
#[msg("Installment cooldown active. Please wait before selling again.")]
InstallmentCooldownActive,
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
