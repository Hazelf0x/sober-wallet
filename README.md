# Sober Wallet

**Rules you set sober, kept when you're not.** A daily loss limit for your trading SOL, enforced on-chain.

**[Try it live on devnet →](https://hazelf0x.github.io/sober-wallet/app/)** (Phantom set to devnet; devnet SOL is free)

![Sober Wallet, light and dark](docs/demo.gif)

## Why
Traders rarely blow up from a lack of skill. They blow up in one bad night: a revenge trade at 2 am, then another.
Every app has a "limit" setting, and every one can be switched off in the moment. A Solana program can't be talked out of it.

## How it works
Put trading SOL in a vault only you can open.

- **Daily allowance.** Each UTC day you can withdraw up to your allowance and not a lamport more.
- **Stricter is instant.** Lower the allowance or lengthen the delay any time.
- **Looser waits.** Raising limits or closing the vault only happens after your delay (e.g. 48 h), and can be cancelled.
- **Always yours.** Every way out pays the wallet that created the vault and needs its signature.

## Trust
- No admin key, no fee, no pause switch. The worst case is *waiting*.
- ~250 lines of Anchor in one file: [`programs/sober-wallet/src/lib.rs`](programs/sober-wallet/src/lib.rs)
- 6 tests: the cap to the lamport, strangers rejected, instant tightening, delayed loosening and exit ([`tests/`](tests/sober-wallet.ts))
- The web page simulates every transaction before asking you to sign, and explains refusals in plain words.

**Program (devnet):** [`D9pNx818xefd2KdbXePsY4uos5Aa9SQksHc8AXPqphNK`](https://explorer.solana.com/address/D9pNx818xefd2KdbXePsY4uos5Aa9SQksHc8AXPqphNK?cluster=devnet)

## Run it
- Web app: `app/index.html` is one static page, no build step (`python -m http.server -d app`).
- Program: Anchor 1.2. `scripts/wsl_build.sh test` builds and runs the tests on a local validator.

Built in the Solana *Perps & Prediction Markets* hackathon (Dec 2026) by **hazelfox** and Claude.
Devnet only: a security review comes before mainnet.
