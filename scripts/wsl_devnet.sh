# Devnet helper. Usage: wsl_devnet.sh fund | deploy
set -e
. "$HOME/.cargo/env"
export PATH="$HOME/.local/share/solana/install/active_release/bin:$HOME/.avm/bin:$HOME/.cargo/bin:$(echo "$PATH" | tr ':' '\n' | grep -v '^/mnt/c' | paste -sd:)"
export NVM_DIR="$HOME/.nvm"; . "$NVM_DIR/nvm.sh"; nvm use 22 >/dev/null
cd "$HOME/sober-wallet"
ME=$(solana address)
echo "deployer: $ME"
case "${1:-fund}" in
  fund)
    for i in 1 2 3; do solana airdrop 1 -u devnet 2>&1 | tail -1 || true; sleep 3; done
    echo "balance: $(solana balance -u devnet)";;
  deploy)
    echo "balance before: $(solana balance -u devnet)"
    anchor deploy --provider.cluster devnet 2>&1 | tail -8
    echo "balance after: $(solana balance -u devnet)"
    solana program show D9pNx818xefd2KdbXePsY4uos5Aa9SQksHc8AXPqphNK -u devnet;;
  idl)
    anchor idl init -f target/idl/sober_wallet.json D9pNx818xefd2KdbXePsY4uos5Aa9SQksHc8AXPqphNK --provider.cluster devnet 2>&1 | tail -6
    echo "balance after: $(solana balance -u devnet)";;
esac
