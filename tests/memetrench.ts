import * as anchor from '@coral-xyz/anchor';
import { BN, Program } from '@coral-xyz/anchor';
import {
  ASSOCIATED_TOKEN_PROGRAM_ID,
  getAccount,
  getAssociatedTokenAddressSync,
  getMint,
  TOKEN_PROGRAM_ID,
} from '@solana/spl-token';
import {
  Keypair,
  LAMPORTS_PER_SOL,
  PublicKey,
  SystemProgram,
} from '@solana/web3.js';
import { expect } from 'chai';

// Seeds matching programs/memetrench/src/constants.rs
const SEED_GLOBAL_CONFIG = Buffer.from('global_config');
const SEED_PRIZE_VAULT = Buffer.from('prize_vault');
const SEED_REFERRAL_ESCROW = Buffer.from('referral_escrow');
const SEED_CLUB_POOL = Buffer.from('pool');
const SEED_CLUB_SOL_VAULT = Buffer.from('vault');
const SEED_POSITION_LOCK = Buffer.from('lock');
const SEED_REFERRER = Buffer.from('referrer');
const SEED_REFERRAL_VAULT = Buffer.from('referral_vault');

const TOKEN_TOTAL_SUPPLY = 1_000_000_000n * 1_000_000n;
const CREATOR_BOND_LAMPORTS = 500_000_000n; // 0.5 SOL
const INITIAL_VIRTUAL_SOL = 30_000_000_000n; // 30 SOL
const INITIAL_VIRTUAL_TOKENS = 1_073_000_000n * 1_000_000n;

function computeBps(amount: bigint, bps: bigint): bigint {
  return (amount * bps) / 10_000n;
}

function splitFeeExact(
  totalFee: bigint,
  hasT1: boolean,
  hasT2: boolean,
  hasT3: boolean
) {
  const platform = computeBps(totalFee, 4_000n);
  const creator = computeBps(totalFee, 50n);
  const t1 = hasT1 ? computeBps(totalFee, 500n) : 0n;
  const t2 = hasT2 ? computeBps(totalFee, 300n) : 0n;
  const t3 = hasT3 ? computeBps(totalFee, 150n) : 0n;
  const prizeVault = totalFee - (platform + creator + t1 + t2 + t3);
  return { prizeVault, t1, t2, t3, creator, platform };
}

function quoteBuyTokensExact(
  vSol: bigint,
  vTok: bigint,
  netSolIn: bigint
): { tokensOut: bigint; newVSol: bigint; newVTok: bigint } {
  const k = vSol * vTok;
  const newVSol = vSol + netSolIn;
  const quotient = k / newVSol;
  const remainder = k % newVSol;
  const newVTok = remainder > 0n ? quotient + 1n : quotient;
  const tokensOut = vTok - newVTok;
  return { tokensOut, newVSol, newVTok };
}

async function airdropSol(
  provider: anchor.AnchorProvider,
  pubkey: PublicKey,
  solAmount: number
) {
  const sig = await provider.connection.requestAirdrop(
    pubkey,
    Math.round(solAmount * LAMPORTS_PER_SOL)
  );
  const latest = await provider.connection.getLatestBlockhash();
  await provider.connection.confirmTransaction(
    {
      signature: sig,
      blockhash: latest.blockhash,
      lastValidBlockHeight: latest.lastValidBlockHeight,
    },
    'confirmed'
  );
}

describe('memetrench', () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);

  const program = anchor.workspace.Memetrench as Program;
  const admin = (provider.wallet as anchor.Wallet).payer;

  const treasury = Keypair.generate();
  const creator = Keypair.generate();
  const refT3 = Keypair.generate();
  const refT2 = Keypair.generate();
  const refT1 = Keypair.generate();
  const trader = Keypair.generate();
  const mintKeypair = Keypair.generate();

  const [globalConfigPda] = PublicKey.findProgramAddressSync(
    [SEED_GLOBAL_CONFIG],
    program.programId
  );
  const [prizeVaultPda] = PublicKey.findProgramAddressSync(
    [SEED_PRIZE_VAULT],
    program.programId
  );
  const [referralEscrowPda] = PublicKey.findProgramAddressSync(
    [SEED_REFERRAL_ESCROW],
    program.programId
  );
  const [clubPoolPda] = PublicKey.findProgramAddressSync(
    [SEED_CLUB_POOL, mintKeypair.publicKey.toBuffer()],
    program.programId
  );
  const [clubSolVaultPda] = PublicKey.findProgramAddressSync(
    [SEED_CLUB_SOL_VAULT, mintKeypair.publicKey.toBuffer()],
    program.programId
  );
  const clubTokenVaultAta = getAssociatedTokenAddressSync(
    mintKeypair.publicKey,
    clubPoolPda,
    true
  );

  const referrerProfilePda = (user: PublicKey) =>
    PublicKey.findProgramAddressSync(
      [SEED_REFERRER, user.toBuffer()],
      program.programId
    )[0];

  const referralVaultPda = (owner: PublicKey) =>
    PublicKey.findProgramAddressSync(
      [SEED_REFERRAL_VAULT, owner.toBuffer()],
      program.programId
    )[0];

  const positionLockPda = (pool: PublicKey, owner: PublicKey) =>
    PublicKey.findProgramAddressSync(
      [SEED_POSITION_LOCK, pool.toBuffer(), owner.toBuffer()],
      program.programId
    )[0];

  before(async () => {
    await Promise.all([
      airdropSol(provider, creator.publicKey, 10),
      airdropSol(provider, refT3.publicKey, 2),
      airdropSol(provider, refT2.publicKey, 2),
      airdropSol(provider, refT1.publicKey, 2),
      airdropSol(provider, trader.publicKey, 15),
    ]);
  });

  it('initializes global config, prize vault PDA, and referral escrow PDA', async () => {
    const seasonDuration = new BN(6 * 86_400);

    await program.methods
      .initializeGlobal(treasury.publicKey, seasonDuration)
      .accounts({
        admin: admin.publicKey,
        globalConfig: globalConfigPda,
        prizeVault: prizeVaultPda,
        referralEscrow: referralEscrowPda,
        systemProgram: SystemProgram.programId,
      })
      .rpc();

    const cfg = await program.account.globalConfig.fetch(globalConfigPda);
    expect(cfg.admin.toBase58()).to.equal(admin.publicKey.toBase58());
    expect(cfg.treasury.toBase58()).to.equal(treasury.publicKey.toBase58());
    expect(cfg.seasonNumber.toNumber()).to.equal(1);
    expect(cfg.paused).to.equal(false);

    const rentMin = await provider.connection.getMinimumBalanceForRentExemption(0);
    const prizeLamports = await provider.connection.getBalance(prizeVaultPda);
    const escrowLamports = await provider.connection.getBalance(referralEscrowPda);
    expect(prizeLamports).to.be.at.least(rentMin);
    expect(escrowLamports).to.be.at.least(rentMin);
  });

  it('launches a club token, escrows 0.5 SOL bond, and revokes Mint & Freeze authorities', async () => {
    const prizeBefore = BigInt(await provider.connection.getBalance(prizeVaultPda));

    await program.methods
      .launchClub('https://memetrench.fun/meta/trenchfc.json')
      .accounts({
        creator: creator.publicKey,
        globalConfig: globalConfigPda,
        prizeVault: prizeVaultPda,
        mint: mintKeypair.publicKey,
        clubPool: clubPoolPda,
        clubSolVault: clubSolVaultPda,
        clubTokenVault: clubTokenVaultAta,
        tokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([creator, mintKeypair])
      .rpc();

    const prizeAfter = BigInt(await provider.connection.getBalance(prizeVaultPda));
    expect(prizeAfter - prizeBefore).to.equal(CREATOR_BOND_LAMPORTS);

    const mintInfo = await getMint(provider.connection, mintKeypair.publicKey);
    expect(mintInfo.supply).to.equal(TOKEN_TOTAL_SUPPLY);
    expect(mintInfo.mintAuthority).to.equal(null);
    expect(mintInfo.freezeAuthority).to.equal(null);

    const vaultTokenAcc = await getAccount(provider.connection, clubTokenVaultAta);
    expect(vaultTokenAcc.amount).to.equal(TOKEN_TOTAL_SUPPLY);

    const pool = await program.account.clubPool.fetch(clubPoolPda);
    expect(pool.creator.toBase58()).to.equal(creator.publicKey.toBase58());
    expect(pool.deepPoolActive).to.equal(false);
    expect(BigInt(pool.solReserveLamports.toString())).to.equal(0n);
  });

  it('links a 3-tier referral chain, blocks self-referral, and initializes pull-based vaults', async () => {
    // Self-referral must revert
    let selfFailed = false;
    try {
      await program.methods
        .linkReferrer(refT1.publicKey)
        .accounts({
          user: refT1.publicKey,
          referrerProfile: referrerProfilePda(refT1.publicKey),
          uplineProfile: null,
          grandUplineProfile: null,
          systemProgram: SystemProgram.programId,
        })
        .signers([refT1])
        .rpc();
    } catch {
      selfFailed = true;
    }
    expect(selfFailed).to.equal(true);

    // Build chain: trader -> refT1 -> refT2 -> refT3
    await program.methods
      .linkReferrer(refT3.publicKey)
      .accounts({
        user: refT2.publicKey,
        referrerProfile: referrerProfilePda(refT2.publicKey),
        uplineProfile: null,
        grandUplineProfile: null,
        systemProgram: SystemProgram.programId,
      })
      .signers([refT2])
      .rpc();

    await program.methods
      .linkReferrer(refT2.publicKey)
      .accounts({
        user: refT1.publicKey,
        referrerProfile: referrerProfilePda(refT1.publicKey),
        uplineProfile: referrerProfilePda(refT2.publicKey),
        grandUplineProfile: null,
        systemProgram: SystemProgram.programId,
      })
      .signers([refT1])
      .rpc();

    await program.methods
      .linkReferrer(refT1.publicKey)
      .accounts({
        user: trader.publicKey,
        referrerProfile: referrerProfilePda(trader.publicKey),
        uplineProfile: referrerProfilePda(refT1.publicKey),
        grandUplineProfile: referrerProfilePda(refT2.publicKey),
        systemProgram: SystemProgram.programId,
      })
      .signers([trader])
      .rpc();

    // Initialize pull-based ReferralVault PDAs for all 3 referrers
    for (const ref of [refT1, refT2, refT3]) {
      await program.methods
        .initializeReferralVault()
        .accounts({
          owner: ref.publicKey,
          referralVault: referralVaultPda(ref.publicKey),
          systemProgram: SystemProgram.programId,
        })
        .signers([ref])
        .rpc();
    }
  });

  it('blocks non-creator anti-snipe buy > 2.5 SOL during first 300 seconds', async () => {
    const traderAta = getAssociatedTokenAddressSync(
      mintKeypair.publicKey,
      trader.publicKey
    );

    let failed = false;
    try {
      await program.methods
        .buyTokens(new BN(3 * LAMPORTS_PER_SOL), new BN(1), false)
        .accounts({
          trader: trader.publicKey,
          globalConfig: globalConfigPda,
          platformTreasury: treasury.publicKey,
          prizeVault: prizeVaultPda,
          clubPool: clubPoolPda,
          clubCreator: creator.publicKey,
          clubSolVault: clubSolVaultPda,
          clubTokenVault: clubTokenVaultAta,
          mint: mintKeypair.publicKey,
          traderTokenAccount: traderAta,
          positionLock: positionLockPda(clubPoolPda, trader.publicKey),
          referralEscrow: referralEscrowPda,
          traderReferrer: referrerProfilePda(trader.publicKey),
          t1Profile: referrerProfilePda(refT1.publicKey),
          t2Profile: referrerProfilePda(refT2.publicKey),
          t1Vault: referralVaultPda(refT1.publicKey),
          t2Vault: referralVaultPda(refT2.publicKey),
          t3Vault: referralVaultPda(refT3.publicKey),
          tokenProgram: TOKEN_PROGRAM_ID,
          associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
        })
        .signers([trader])
        .rpc();
    } catch (err: any) {
      failed = true;
      expect(String(err)).to.include('AntiSnipeCapExceeded');
    }
    expect(failed).to.equal(true);
  });

  it('enforces exact 50/5/3/1.5/0.5/40 fee split into pull-based referral escrow & checks slippage', async () => {
    const solIn = 2_000_000_000n; // 2.0 SOL (within anti-snipe cap)
    const totalFee = computeBps(solIn, 100n); // 1% buy fee = 0.02 SOL
    const netSolIn = solIn - totalFee;
    const expectedSplit = splitFeeExact(totalFee, true, true, true);
    const expectedQuote = quoteBuyTokensExact(
      INITIAL_VIRTUAL_SOL,
      INITIAL_VIRTUAL_TOKENS,
      netSolIn
    );

    const traderAta = getAssociatedTokenAddressSync(
      mintKeypair.publicKey,
      trader.publicKey
    );

    // Slippage guard must revert if min_tokens_out is impossibly high
    let slippageFailed = false;
    try {
      await program.methods
        .buyTokens(
          new BN(solIn.toString()),
          new BN((expectedQuote.tokensOut + 1n).toString()),
          true
        )
        .accounts({
          trader: trader.publicKey,
          globalConfig: globalConfigPda,
          platformTreasury: treasury.publicKey,
          prizeVault: prizeVaultPda,
          clubPool: clubPoolPda,
          clubCreator: creator.publicKey,
          clubSolVault: clubSolVaultPda,
          clubTokenVault: clubTokenVaultAta,
          mint: mintKeypair.publicKey,
          traderTokenAccount: traderAta,
          positionLock: positionLockPda(clubPoolPda, trader.publicKey),
          referralEscrow: referralEscrowPda,
          traderReferrer: referrerProfilePda(trader.publicKey),
          t1Profile: referrerProfilePda(refT1.publicKey),
          t2Profile: referrerProfilePda(refT2.publicKey),
          t1Vault: referralVaultPda(refT1.publicKey),
          t2Vault: referralVaultPda(refT2.publicKey),
          t3Vault: referralVaultPda(refT3.publicKey),
          tokenProgram: TOKEN_PROGRAM_ID,
          associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
        })
        .signers([trader])
        .rpc();
    } catch (err: any) {
      slippageFailed = true;
      expect(String(err)).to.include('SlippageExceeded');
    }
    expect(slippageFailed).to.equal(true);

    // Capture balances before exact swap
    const treasuryBefore = BigInt(await provider.connection.getBalance(treasury.publicKey));
    const creatorBefore = BigInt(await provider.connection.getBalance(creator.publicKey));
    const prizeBefore = BigInt(await provider.connection.getBalance(prizeVaultPda));
    const escrowBefore = BigInt(await provider.connection.getBalance(referralEscrowPda));

    await program.methods
      .buyTokens(
        new BN(solIn.toString()),
        new BN(expectedQuote.tokensOut.toString()),
        true // opt into 30/70 Vault Lock (1.5x XP)
      )
      .accounts({
        trader: trader.publicKey,
        globalConfig: globalConfigPda,
        platformTreasury: treasury.publicKey,
        prizeVault: prizeVaultPda,
        clubPool: clubPoolPda,
        clubCreator: creator.publicKey,
        clubSolVault: clubSolVaultPda,
        clubTokenVault: clubTokenVaultAta,
        mint: mintKeypair.publicKey,
        traderTokenAccount: traderAta,
        positionLock: positionLockPda(clubPoolPda, trader.publicKey),
        referralEscrow: referralEscrowPda,
        traderReferrer: referrerProfilePda(trader.publicKey),
        t1Profile: referrerProfilePda(refT1.publicKey),
        t2Profile: referrerProfilePda(refT2.publicKey),
        t1Vault: referralVaultPda(refT1.publicKey),
        t2Vault: referralVaultPda(refT2.publicKey),
        t3Vault: referralVaultPda(refT3.publicKey),
        tokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([trader])
      .rpc();

    const treasuryAfter = BigInt(await provider.connection.getBalance(treasury.publicKey));
    const creatorAfter = BigInt(await provider.connection.getBalance(creator.publicKey));
    const prizeAfter = BigInt(await provider.connection.getBalance(prizeVaultPda));
    const escrowAfter = BigInt(await provider.connection.getBalance(referralEscrowPda));

    expect(treasuryAfter - treasuryBefore).to.equal(expectedSplit.platform);
    expect(creatorAfter - creatorBefore).to.equal(expectedSplit.creator);
    expect(prizeAfter - prizeBefore).to.equal(expectedSplit.prizeVault);
    expect(escrowAfter - escrowBefore).to.equal(
      expectedSplit.t1 + expectedSplit.t2 + expectedSplit.t3
    );

    const v1 = await program.account.referralVault.fetch(referralVaultPda(refT1.publicKey));
    const v2 = await program.account.referralVault.fetch(referralVaultPda(refT2.publicKey));
    const v3 = await program.account.referralVault.fetch(referralVaultPda(refT3.publicKey));
    expect(BigInt(v1.claimableLamports.toString())).to.equal(expectedSplit.t1);
    expect(BigInt(v2.claimableLamports.toString())).to.equal(expectedSplit.t2);
    expect(BigInt(v3.claimableLamports.toString())).to.equal(expectedSplit.t3);

    const lock = await program.account.positionLock.fetch(
      positionLockPda(clubPoolPda, trader.publicKey)
    );
    expect(lock.lockEnabled).to.equal(true);
    // 2.0 SOL = 200 base XP * 1.5x = 300 XP
    expect(lock.xpPoints.toNumber()).to.equal(300);

    // Check solvency invariant on isolated club_sol_vault PDA
    const rentMin = BigInt(await provider.connection.getMinimumBalanceForRentExemption(0));
    const vaultLamports = BigInt(await provider.connection.getBalance(clubSolVaultPda));
    const pool = await program.account.clubPool.fetch(clubPoolPda);
    expect(vaultLamports).to.be.at.least(
      rentMin + BigInt(pool.solReserveLamports.toString())
    );
  });

  it('blocks skipping a linked referrer vault (MissingReferralVault)', async () => {
    const traderAta = getAssociatedTokenAddressSync(
      mintKeypair.publicKey,
      trader.publicKey
    );

    let failed = false;
    try {
      await program.methods
        .buyTokens(new BN(100_000_000), new BN(1), false)
        .accounts({
          trader: trader.publicKey,
          globalConfig: globalConfigPda,
          platformTreasury: treasury.publicKey,
          prizeVault: prizeVaultPda,
          clubPool: clubPoolPda,
          clubCreator: creator.publicKey,
          clubSolVault: clubSolVaultPda,
          clubTokenVault: clubTokenVaultAta,
          mint: mintKeypair.publicKey,
          traderTokenAccount: traderAta,
          positionLock: positionLockPda(clubPoolPda, trader.publicKey),
          referralEscrow: referralEscrowPda,
          traderReferrer: referrerProfilePda(trader.publicKey),
          t1Profile: null,
          t2Profile: null,
          t1Vault: null,
          t2Vault: null,
          t3Vault: null,
          tokenProgram: TOKEN_PROGRAM_ID,
          associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
        })
        .signers([trader])
        .rpc();
    } catch (err: any) {
      failed = true;
      expect(String(err)).to.include('MissingReferralVault');
    }
    expect(failed).to.equal(true);
  });

  it('enforces 10% installment cap & 30s cooldown on locked sells', async () => {
    const traderAta = getAssociatedTokenAddressSync(
      mintKeypair.publicKey,
      trader.publicKey
    );
    const lock = await program.account.positionLock.fetch(
      positionLockPda(clubPoolPda, trader.publicKey)
    );
    const bought = BigInt(lock.seasonBoughtTokens.toString());
    const overStep = bought / 10n + 1n;

    // Exceeding 10% step must revert
    let stepFailed = false;
    try {
      await program.methods
        .sellTokens(new BN(overStep.toString()), new BN(1))
        .accounts({
          trader: trader.publicKey,
          globalConfig: globalConfigPda,
          platformTreasury: treasury.publicKey,
          prizeVault: prizeVaultPda,
          clubPool: clubPoolPda,
          clubCreator: creator.publicKey,
          clubSolVault: clubSolVaultPda,
          clubTokenVault: clubTokenVaultAta,
          mint: mintKeypair.publicKey,
          traderTokenAccount: traderAta,
          positionLock: positionLockPda(clubPoolPda, trader.publicKey),
          referralEscrow: referralEscrowPda,
          traderReferrer: referrerProfilePda(trader.publicKey),
          t1Profile: referrerProfilePda(refT1.publicKey),
          t2Profile: referrerProfilePda(refT2.publicKey),
          t1Vault: referralVaultPda(refT1.publicKey),
          t2Vault: referralVaultPda(refT2.publicKey),
          t3Vault: referralVaultPda(refT3.publicKey),
          tokenProgram: TOKEN_PROGRAM_ID,
          associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
        })
        .signers([trader])
        .rpc();
    } catch (err: any) {
      stepFailed = true;
      expect(String(err)).to.include('InstallmentStepExceeded');
    }
    expect(stepFailed).to.equal(true);

    // Valid 10% installment succeeds
    const validStep = bought / 10n;
    await program.methods
      .sellTokens(new BN(validStep.toString()), new BN(1))
      .accounts({
        trader: trader.publicKey,
        globalConfig: globalConfigPda,
        platformTreasury: treasury.publicKey,
        prizeVault: prizeVaultPda,
        clubPool: clubPoolPda,
        clubCreator: creator.publicKey,
        clubSolVault: clubSolVaultPda,
        clubTokenVault: clubTokenVaultAta,
        mint: mintKeypair.publicKey,
        traderTokenAccount: traderAta,
        positionLock: positionLockPda(clubPoolPda, trader.publicKey),
        referralEscrow: referralEscrowPda,
        traderReferrer: referrerProfilePda(trader.publicKey),
        t1Profile: referrerProfilePda(refT1.publicKey),
        t2Profile: referrerProfilePda(refT2.publicKey),
        t1Vault: referralVaultPda(refT1.publicKey),
        t2Vault: referralVaultPda(refT2.publicKey),
        t3Vault: referralVaultPda(refT3.publicKey),
        tokenProgram: TOKEN_PROGRAM_ID,
        associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([trader])
      .rpc();

    // Immediate second sell must revert due to 30s cooldown
    let cooldownFailed = false;
    try {
      await program.methods
        .sellTokens(new BN(validStep.toString()), new BN(1))
        .accounts({
          trader: trader.publicKey,
          globalConfig: globalConfigPda,
          platformTreasury: treasury.publicKey,
          prizeVault: prizeVaultPda,
          clubPool: clubPoolPda,
          clubCreator: creator.publicKey,
          clubSolVault: clubSolVaultPda,
          clubTokenVault: clubTokenVaultAta,
          mint: mintKeypair.publicKey,
          traderTokenAccount: traderAta,
          positionLock: positionLockPda(clubPoolPda, trader.publicKey),
          referralEscrow: referralEscrowPda,
          traderReferrer: referrerProfilePda(trader.publicKey),
          t1Profile: referrerProfilePda(refT1.publicKey),
          t2Profile: referrerProfilePda(refT2.publicKey),
          t1Vault: referralVaultPda(refT1.publicKey),
          t2Vault: referralVaultPda(refT2.publicKey),
          t3Vault: referralVaultPda(refT3.publicKey),
          tokenProgram: TOKEN_PROGRAM_ID,
          associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
        })
        .signers([trader])
        .rpc();
    } catch (err: any) {
      cooldownFailed = true;
      expect(String(err)).to.include('InstallmentCooldownActive');
    }
    expect(cooldownFailed).to.equal(true);
  });

  it('allows pull-based referral claims and blocks double-claiming', async () => {
    const refVault = referralVaultPda(refT1.publicKey);
    const beforeState = await program.account.referralVault.fetch(refVault);
    const expectedClaim = BigInt(beforeState.claimableLamports.toString());
    expect(expectedClaim > 0n).to.equal(true);

    const escrowBefore = BigInt(await provider.connection.getBalance(referralEscrowPda));

    await program.methods
      .claimReferralRewards()
      .accounts({
        owner: refT1.publicKey,
        globalConfig: globalConfigPda,
        referralEscrow: referralEscrowPda,
        referralVault: refVault,
        systemProgram: SystemProgram.programId,
      })
      .signers([refT1])
      .rpc();

    const escrowAfter = BigInt(await provider.connection.getBalance(referralEscrowPda));
    expect(escrowBefore - escrowAfter).to.equal(expectedClaim);

    const afterState = await program.account.referralVault.fetch(refVault);
    expect(BigInt(afterState.claimableLamports.toString())).to.equal(0n);
    expect(BigInt(afterState.totalClaimedLamports.toString())).to.equal(expectedClaim);

    // Double claim must revert with NothingToClaim
    let doubleClaimFailed = false;
    try {
      await program.methods
        .claimReferralRewards()
        .accounts({
          owner: refT1.publicKey,
          globalConfig: globalConfigPda,
          referralEscrow: referralEscrowPda,
          referralVault: refVault,
          systemProgram: SystemProgram.programId,
        })
        .signers([refT1])
        .rpc();
    } catch (err: any) {
      doubleClaimFailed = true;
      expect(String(err)).to.include('NothingToClaim');
    }
    expect(doubleClaimFailed).to.equal(true);
  });

  it('rolls over season while preserving 100% of club liquidity pool reserves', async () => {
    const poolBefore = await program.account.clubPool.fetch(clubPoolPda);
    const vaultBefore = await provider.connection.getBalance(clubSolVaultPda);

    await program.methods
      .rolloverSeason()
      .accounts({
        admin: admin.publicKey,
        globalConfig: globalConfigPda,
      })
      .rpc();

    const cfgAfter = await program.account.globalConfig.fetch(globalConfigPda);
    const poolAfter = await program.account.clubPool.fetch(clubPoolPda);
    const vaultAfter = await provider.connection.getBalance(clubSolVaultPda);

    expect(cfgAfter.seasonNumber.toNumber()).to.equal(2);
    expect(poolAfter.solReserveLamports.toString()).to.equal(
      poolBefore.solReserveLamports.toString()
    );
    expect(vaultAfter).to.equal(vaultBefore);
  });
});
