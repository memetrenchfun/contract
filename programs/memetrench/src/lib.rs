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

// Deployed Devnet v2 Program ID (replace with fresh keypair + audited ID before Mainnet)
declare_id!("CinVB1zuZD1YqDkPSyGR6Whve5w4mxqoL4PKt9SxwqSz");

#[program]
pub mod memetrench {
    use super::*;

    /// Initializes the global configuration PDA and isolated Prize Vault PDA.
    /// On Mainnet, `admin` MUST be a Squads 3-of-5 hardware multisig.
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
        cfg.prev_season_ended_at = 0;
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

        // Seed prize_vault and referral_escrow with rent-exempt minimum so they stay alive permanently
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

    /// Emergency circuit breaker — multisig admin only.
    pub fn set_paused(ctx: Context<AdminOnly>, paused: bool) -> Result<()> {
        ctx.accounts.global_config.paused = paused;
        emit!(PauseToggled {
            admin: ctx.accounts.admin.key(),
            paused,
            timestamp: Clock::get()?.unix_timestamp,
        });
        Ok(())
    }

    /// Queues a treasury update subject to a 48-hour public timelock.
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

    /// Executes a queued treasury update once the 48-hour timelock has elapsed.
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

    /// Queues an admin (multisig) transfer subject to a 48-hour public timelock.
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

    /// Executes a queued admin transfer once the 48-hour timelock has elapsed.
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

    /// Links a permanent upline referrer once. Prevents self-referral and short cycles.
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

        // Guard against 2-hop and 3-hop cycles using optional provided upline profiles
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

    /// Launches a new Club token inside an isolated PDA pool:
    /// - Collects 0.5 SOL creator anti-rug bond into the Prize Vault PDA escrow
    /// - Mints fixed 1,000,000,000 supply into club_token_vault
    /// - Immediately revokes both MintTokens and FreezeAccount authorities
    /// - Starts the 300-second anti-snipe buy cap (2.5 SOL max for non-creators)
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

        // 1. Transfer 0.5 SOL creator anti-rug bond into isolated Prize Vault PDA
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

        // 2. Fund isolated club_sol_vault PDA with rent-exempt minimum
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

        // 3. Mint exact fixed 1B supply into club_token_vault owned by club_pool PDA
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

        // 4. Permanently revoke MintTokens authority (fixed supply forever)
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

        // 5. Permanently revoke FreezeAccount authority (no wallet freezing ever)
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

        // Verify post-mint authorities are strictly None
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
        pool.hourly_window_start = clock.unix_timestamp;
        pool.hourly_high_price_scaled = compute_spot_price_scaled(
            INITIAL_VIRTUAL_SOL_RESERVES,
            INITIAL_VIRTUAL_TOKEN_RESERVES,
        )?;
        pool.unlock_paused_until = 0;
        pool.bump = pool_bump;
        pool.vault_bump = vault_bump;

        let cfg = &mut ctx.accounts.global_config;
        cfg.total_clubs_launched = cfg
            .total_clubs_launched
            .checked_add(1)
            .ok_or(MemetrenchError::MathOverflow)?;

        // Solvency invariant on brand-new vault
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

    /// Buys club tokens on the isolated bonding curve / Champions Deep Pool.
    /// Enforces: 1% fee split (50/5/3/1.5/0.5/40), 300s anti-snipe cap (2.5 SOL),
    /// creator 10% supply launch cap, slippage guard, 3-tier vault lock (0/1/2),
    /// and vault solvency invariant.
    pub fn buy_tokens(
        ctx: Context<TradeTokens>,
        sol_in: u64,
        min_tokens_out: u64,
        lock_mode: u8,
    ) -> Result<()> {
        require!(
            !ctx.accounts.global_config.paused,
            MemetrenchError::ProtocolPaused
        );
        require!(sol_in > 0, MemetrenchError::InvalidAmount);
        require!(
            lock_mode <= LOCK_MODE_LOCKED,
            MemetrenchError::InvalidLockMode
        );

        let clock = Clock::get()?;
        let is_creator = ctx.accounts.trader.key() == ctx.accounts.club_pool.creator;

        // Launch Anti-Snipe Guard: first 5 minutes capped at 2.5 SOL for non-creators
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

        // Exact 1% fee calculation & deterministic split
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

        // Constant-product checked u128 AMM quote (rounds down tokens_out)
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

        // Creator initial buy cap: max 10% of total 1B supply during launch window
        let launch_elapsed = clock
            .unix_timestamp
            .saturating_sub(ctx.accounts.club_pool.launched_at);
        if is_creator && launch_elapsed < ANTI_SNIPE_WINDOW_SECONDS {
            let max_creator_tokens = compute_bps(TOKEN_TOTAL_SUPPLY, CREATOR_INITIAL_BUY_MAX_SUPPLY_BPS)?;
            let next_creator_bought = ctx
                .accounts
                .position_lock
                .creator_launch_bought_tokens
                .checked_add(tokens_out)
                .ok_or(MemetrenchError::MathOverflow)?;
            require!(
                next_creator_bought <= max_creator_tokens,
                MemetrenchError::CreatorInitialBuyCapExceeded
            );
        }

        // 1. Transfer net_sol_in directly into this club's isolated SOL vault PDA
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

        // 2. Route exact fee split directly from buyer (referrals go to pull-based escrow PDA)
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

        // Credit exact claimable lamports on each verified ReferralVault PDA
        credit_referral_vaults(
            &mut ctx.accounts.t1_vault,
            &mut ctx.accounts.t2_vault,
            &mut ctx.accounts.t3_vault,
            &split,
        )?;

        // 3. Deliver SPL tokens from club_token_vault to trader ATA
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

        // 4. Update isolated pool reserves (no external DEX migration — flips Deep Pool flag)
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

        // Refresh rolling 1h peak price tracker for the unlock circuit breaker
        update_hourly_peak_price(pool, new_v_sol, new_v_tok, clock.unix_timestamp, false)?;

        // 5. Update PositionLock (creators forced 30/70 lock; traders choose 0/1/2, upgrade-only in-season)
        let season = ctx.accounts.global_config.season_number;
        let requested_mode = if is_creator {
            LOCK_MODE_LOCKED
        } else {
            lock_mode
        };
        let lock = &mut ctx.accounts.position_lock;
        let trader_key_bytes = ctx.accounts.trader.key().to_bytes();
        let pool_key_bytes = pool.key().to_bytes();

        if lock.owner == Pubkey::default() {
            lock.owner = ctx.accounts.trader.key();
            lock.club_pool = pool.key();
            lock.is_creator = is_creator;
            lock.lock_season = season;
            lock.lock_mode = requested_mode;
            lock.unlock_stagger_seconds =
                compute_unlock_stagger_seconds(&trader_key_bytes, &pool_key_bytes);
            lock.bump = ctx.bumps.position_lock;
        } else if lock.lock_season != season {
            // Preserve any unvested locked tokens across season boundary (prevents lock bypass)
            let prev_ended = if ctx.accounts.global_config.prev_season_ended_at > 0 {
                Some(ctx.accounts.global_config.prev_season_ended_at)
            } else {
                None
            };
            let (prev_allowed_bps, _) = compute_sellable_budget_bps(
                lock.lock_mode,
                clock.unix_timestamp,
                prev_ended,
                lock.unlock_stagger_seconds,
            );
            let carry_locked = if lock.lock_mode == LOCK_MODE_UNLOCKED || prev_allowed_bps >= BPS_DENOMINATOR {
                0
            } else {
                let locked_bps = BPS_DENOMINATOR.saturating_sub(prev_allowed_bps);
                let unvested = compute_bps(lock.season_bought_tokens, locked_bps)?;
                let remaining = lock
                    .season_bought_tokens
                    .saturating_sub(lock.season_sold_tokens);
                unvested.min(remaining)
            };
            lock.lock_season = season;
            lock.season_bought_tokens = carry_locked;
            lock.season_sold_tokens = 0;
            lock.last_sell_at = 0;
            lock.season_volume_lamports = 0;
            lock.lock_mode = if carry_locked > 0 {
                lock.lock_mode.max(requested_mode)
            } else {
                requested_mode
            };
        } else {
            // Within active season: lock tier can only tighten (0 -> 1 -> 2), never loosen
            lock.lock_mode = lock.lock_mode.max(requested_mode);
        }

        if is_creator && launch_elapsed < ANTI_SNIPE_WINDOW_SECONDS {
            lock.creator_launch_bought_tokens = lock
                .creator_launch_bought_tokens
                .checked_add(tokens_out)
                .ok_or(MemetrenchError::MathOverflow)?;
        }
        lock.season_bought_tokens = lock
            .season_bought_tokens
            .checked_add(tokens_out)
            .ok_or(MemetrenchError::MathOverflow)?;
        lock.season_volume_lamports = lock
            .season_volume_lamports
            .checked_add(sol_in)
            .ok_or(MemetrenchError::MathOverflow)?;
        let xp_gain = compute_xp_for_mode(sol_in, lock.lock_mode)?;
        lock.xp_points = lock
            .xp_points
            .checked_add(xp_gain)
            .ok_or(MemetrenchError::MathOverflow)?;

        // 6. Update global Proof-of-Reserves counters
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

        // 7. Mandatory solvency invariant check after every swap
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
            lock_mode: lock.lock_mode,
            is_unlock_window: false,
            timestamp: clock.unix_timestamp,
        });

        Ok(())
    }

    /// Sells club tokens back to the isolated bonding curve / Champions Deep Pool.
    /// Enforces: 2% fee split (50/5/3/1.5/0.5/40), 3-tier running sell budget
    /// (10%/tx & 10m cooldown in-season; 48h timelock + 0-12h stagger + 10%/day
    /// release + 5%/tx & 30m cooldown post-season + 35%/1h circuit breaker),
    /// slippage guard (`min_sol_out`), and vault solvency invariant.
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

        // Determine whether this position is in active season or post-season unlock window
        let lock = &mut ctx.accounts.position_lock;
        let effective_mode = if is_creator {
            LOCK_MODE_LOCKED
        } else {
            lock.lock_mode
        };

        let season_ended_at = if lock.lock_season < season
            && ctx.accounts.global_config.prev_season_ended_at > 0
        {
            Some(ctx.accounts.global_config.prev_season_ended_at)
        } else if clock.unix_timestamp >= ctx.accounts.global_config.season_ends_at {
            Some(ctx.accounts.global_config.season_ends_at)
        } else {
            None
        };

        let (allowed_bps, is_unlock_window) = compute_sellable_budget_bps(
            effective_mode,
            clock.unix_timestamp,
            season_ended_at,
            lock.unlock_stagger_seconds,
        );

        let enforces_lock = effective_mode != LOCK_MODE_UNLOCKED && lock.season_bought_tokens > 0;
        if enforces_lock && (allowed_bps < BPS_DENOMINATOR || is_unlock_window) {
            if is_unlock_window {
                require!(
                    clock.unix_timestamp >= ctx.accounts.club_pool.unlock_paused_until,
                    MemetrenchError::UnlockCircuitBreakerActive
                );
            }

            let cooldown = if is_unlock_window {
                POST_SEASON_SELL_COOLDOWN_SECONDS
            } else {
                SELL_COOLDOWN_SECONDS
            };
            if lock.last_sell_at > 0 {
                require!(
                    clock.unix_timestamp >= lock.last_sell_at.saturating_add(cooldown),
                    MemetrenchError::InstallmentCooldownActive
                );
            }

            let max_tx_bps = if is_unlock_window {
                POST_SEASON_MAX_SELL_PER_TX_BPS
            } else {
                MAX_SELL_PER_TX_BPS
            };
            let max_step = compute_bps(lock.season_bought_tokens, max_tx_bps)?.max(1);
            require!(
                tokens_in <= max_step,
                MemetrenchError::InstallmentStepExceeded
            );

            let max_allowed_tokens = compute_bps(lock.season_bought_tokens, allowed_bps)?;
            let next_sold = lock
                .season_sold_tokens
                .checked_add(tokens_in)
                .ok_or(MemetrenchError::MathOverflow)?;
            if next_sold > max_allowed_tokens {
                if is_unlock_window {
                    return err!(MemetrenchError::PostSeasonTimelockActive);
                }
                return err!(MemetrenchError::TokensVaultLocked);
            }

            lock.season_sold_tokens = next_sold;
            lock.last_sell_at = clock.unix_timestamp;
        }

        // Constant-product checked u128 AMM quote (rounds down gross_sol_out)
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

        // 1. Transfer SPL tokens from trader to club_token_vault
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

        // 2. Transfer net_sol_out and fee split from isolated club_sol_vault PDA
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

        // Credit exact claimable lamports on each verified ReferralVault PDA
        credit_referral_vaults(
            &mut ctx.accounts.t1_vault,
            &mut ctx.accounts.t2_vault,
            &mut ctx.accounts.t3_vault,
            &split,
        )?;

        // 3. Update isolated pool reserves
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

        // Track 1h price peak and trip 24h pause if >35% drop occurs during unlock window
        update_hourly_peak_price(
            pool,
            new_v_sol,
            new_v_tok,
            clock.unix_timestamp,
            is_unlock_window,
        )?;

        // 4. Update global counters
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

        // 5. Mandatory solvency invariant check after every sell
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
            lock_mode: effective_mode,
            is_unlock_window,
            timestamp: clock.unix_timestamp,
        });

        Ok(())
    }

    /// Advances to the next weekly season while preserving 100% of club liquidity pools.
    /// Anchors `prev_season_ended_at` for the 48h timelock + 7-day staggered unlock schedule.
    pub fn rollover_season(ctx: Context<AdminOnly>) -> Result<()> {
        let clock = Clock::get()?;
        let cfg = &mut ctx.accounts.global_config;
        cfg.prev_season_ended_at = clock.unix_timestamp;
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

    /// Disburses a finalized Top 10 season prize from the isolated Prize Vault PDA.
    /// Uses a one-time PrizeClaimRecord PDA to prevent double-claiming.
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

    /// Initializes a referrer's pull-based claimable reward vault PDA once.
    pub fn initialize_referral_vault(ctx: Context<InitializeReferralVault>) -> Result<()> {
        let vault = &mut ctx.accounts.referral_vault;
        vault.owner = ctx.accounts.owner.key();
        vault.claimable_lamports = 0;
        vault.total_claimed_lamports = 0;
        vault.bump = ctx.bumps.referral_vault;
        Ok(())
    }

    /// Pull-based referral claim (Checks-Effects-Interactions).
    /// Referrer withdraws accrued 5% / 3% / 1.5% commissions directly from `referral_escrow`.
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

        // Effects before external transfer (CEI pattern)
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

    // NOTE: There is intentionally NO instruction to withdraw arbitrary SOL from
    // `club_sol_vault`. Club liquidity stays permanently on-platform and can only
    // leave through valid AMM `sell_tokens` trades.
}

// ---------- Helpers ----------

fn update_hourly_peak_price(
    pool: &mut ClubPool,
    v_sol: u128,
    v_tok: u128,
    now: i64,
    check_circuit_breaker: bool,
) -> Result<()> {
    let price_scaled = compute_spot_price_scaled(v_sol, v_tok)?;
    let window_expired = now.saturating_sub(pool.hourly_window_start) >= UNLOCK_CIRCUIT_BREAKER_WINDOW_SECONDS;
    if window_expired || pool.hourly_high_price_scaled == 0 {
        pool.hourly_window_start = now;
        pool.hourly_high_price_scaled = price_scaled;
        return Ok(());
    }
    if price_scaled > pool.hourly_high_price_scaled {
        pool.hourly_high_price_scaled = price_scaled;
        return Ok(());
    }
    if check_circuit_breaker && is_circuit_breaker_triggered(pool.hourly_high_price_scaled, price_scaled) {
        pool.unlock_paused_until = now.saturating_add(UNLOCK_CIRCUIT_BREAKER_PAUSE_SECONDS);
        emit!(UnlockCircuitBreakerTripped {
            mint: pool.mint,
            peak_price_scaled: pool.hourly_high_price_scaled,
            current_price_scaled: price_scaled,
            paused_until: pool.unlock_paused_until,
        });
    }
    Ok(())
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

    // Canonical PDA is always passed in TradeTokens; if uninitialized, trader has no referrer yet.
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

// ---------- Account Contexts ----------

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

    /// Optional upline profile to detect 2-hop referral cycles
    pub upline_profile: Option<Box<Account<'info, ReferrerProfile>>>,
    /// Optional grand-upline profile to detect 3-hop referral cycles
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
    /// cannot omit it to skip paying upline referral rewards. Deserialized only when initialized.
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

// ---------- Events ----------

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
    pub lock_mode: u8,
    pub is_unlock_window: bool,
    pub timestamp: i64,
}

#[event]
pub struct UnlockCircuitBreakerTripped {
    pub mint: Pubkey,
    pub peak_price_scaled: u128,
    pub current_price_scaled: u128,
    pub paused_until: i64,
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
