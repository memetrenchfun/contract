#!/usr/bin/env bash
set -euo pipefail

# memetrench.fun — Solana Devnet Deployment Script
# Run from a machine with Rust, Solana CLI, and Anchor 0.30.1 installed.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

echo "Checking prerequisites..."
for cmd in rustc cargo solana anchor; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "Error: '$cmd' is not installed. See https://www.anchor-lang.com/docs/installation"
    exit 1
  fi
done

echo "Configuring Solana CLI for devnet..."
solana config set --url https://api.devnet.solana.com >/dev/null

WALLET_PUBKEY="$(solana address)"
echo "Deployer wallet: $WALLET_PUBKEY"
solana balance || true

echo "Running Rust unit tests..."
cargo test --workspace

echo "Syncing Anchor program ID and building SBF binary..."
anchor keys sync
anchor build

PROGRAM_ID="$(solana address -k target/deploy/memetrench-keypair.json)"
echo "Program ID: $PROGRAM_ID"

echo "Deploying to Solana Devnet..."
anchor deploy --provider.cluster devnet

echo ""
echo "Deployment complete!"
echo "Add this environment variable in your app settings (or .env):"
echo "  VITE_MEMETRENCH_PROGRAM_ID=\"$PROGRAM_ID\""
echo ""
echo "Once set, launches, buys, sells, and referral claims automatically switch"
echo "to live on-chain Anchor ClubPool / ReferralVault PDAs."
