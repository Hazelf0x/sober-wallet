# Sync the Windows sources into the WSL Anchor workspace and build (optionally test).
# Usage (from Windows): wsl -d Ubuntu -- bash -l /mnt/c/ClaudeProjects/SolanaTrenches/sober-wallet/scripts/wsl_build.sh [test]
set -e
. "$HOME/.cargo/env"
export PATH="$HOME/.local/share/solana/install/active_release/bin:$HOME/.avm/bin:$HOME/.cargo/bin:$PATH"
export NVM_DIR="$HOME/.nvm"; . "$NVM_DIR/nvm.sh"
# the mocha/yargs versions Anchor's template pins break on Node 26; use Node 22 LTS
nvm ls 22 >/dev/null 2>&1 || nvm install 22 >/dev/null
nvm use 22 >/dev/null; command -v yarn >/dev/null || npm i -g yarn >/dev/null
SRC=/mnt/c/ClaudeProjects/SolanaTrenches/sober-wallet
W="$HOME/sober-wallet"
cd "$W"
rm -rf programs/sober-wallet/src/instructions programs/sober-wallet/src/instructions.rs \
       programs/sober-wallet/src/constants.rs programs/sober-wallet/src/error.rs programs/sober-wallet/src/state.rs
cp "$SRC/programs/sober-wallet/src/lib.rs" programs/sober-wallet/src/lib.rs
rm -f tests/*.ts; cp "$SRC/tests/sober-wallet.ts" tests/
[ -f "$HOME/.config/solana/id.json" ] || solana-keygen new --no-bip39-passphrase -s -o "$HOME/.config/solana/id.json" >/dev/null
anchor build 2>&1 | grep -vE "^\s*(Compiling|Downloaded|Downloading)" | tail -40
ls -la target/deploy/
if [ "${1:-}" = "test" ]; then
  # Anchor 1.x defaults to surfpool; use the standard solana-test-validator instead
  pkill -f solana-test-validator 2>/dev/null || true
  rm -rf /tmp/sw-ledger
  (solana-test-validator --reset --quiet --ledger /tmp/sw-ledger >/tmp/sw-validator.log 2>&1 &)
  for i in $(seq 1 60); do solana -u localhost cluster-version >/dev/null 2>&1 && break; sleep 1; done
  echo "validator: $(solana -u localhost cluster-version)"
  anchor test --skip-local-validator --skip-build 2>&1 | tail -60
  pkill -f solana-test-validator 2>/dev/null || true
fi
