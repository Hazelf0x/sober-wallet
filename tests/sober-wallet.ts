// Sober Wallet tests: run with `anchor test` (local validator). Uses the 60 s minimum delay, so one ~65 s wait.
import * as anchor from "@anchor-lang/core";
import { Program, BN } from "@anchor-lang/core";
import { Keypair, LAMPORTS_PER_SOL, PublicKey, SystemProgram } from "@solana/web3.js";
import { assert } from "chai";
import { SoberWallet } from "../target/types/sober_wallet";

const SOL = (n: number) => new BN(Math.round(n * LAMPORTS_PER_SOL));
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function expectErr(p: Promise<unknown>, name: string) {
  try { await p; } catch (e: any) {
    const s = String(e?.error?.errorCode?.code ?? e?.message ?? e);
    assert.include(s, name, `expected ${name}, got ${s}`);
    return;
  }
  assert.fail(`expected ${name}, but it succeeded`);
}

describe("sober_wallet", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);
  const program = anchor.workspace.soberWallet as Program<SoberWallet>;
  const conn = provider.connection;

  const user = Keypair.generate();
  const stranger = Keypair.generate();
  const vaultOf = (k: PublicKey) => PublicKey.findProgramAddressSync([Buffer.from("vault"), k.toBuffer()], program.programId)[0];
  const vault = vaultOf(user.publicKey);
  const bal = (k: PublicKey) => conn.getBalance(k);

  before(async () => {
    for (const k of [user, stranger]) {
      const sig = await conn.requestAirdrop(k.publicKey, 10 * LAMPORTS_PER_SOL);
      await conn.confirmTransaction(sig, "confirmed");
    }
  });

  it("creates a vault and takes a deposit", async () => {
    await program.methods.initialize(SOL(1), new BN(60)).accountsPartial({ owner: user.publicKey }).signers([user]).rpc();
    await program.methods.deposit(SOL(5)).accountsPartial({ payer: user.publicKey, vault }).signers([user]).rpc();
    const v = await program.account.vault.fetch(vault);
    assert.equal(v.owner.toBase58(), user.publicKey.toBase58());
    assert.equal(v.dailyAllowance.toString(), SOL(1).toString());
    assert.isAtLeast(await bal(vault), 5 * LAMPORTS_PER_SOL);
  });

  it("rejects bad rules", async () => {
    const other = Keypair.generate();
    const sig = await conn.requestAirdrop(other.publicKey, LAMPORTS_PER_SOL);
    await conn.confirmTransaction(sig, "confirmed");
    await expectErr(program.methods.initialize(SOL(1), new BN(10)).accountsPartial({ owner: other.publicKey }).signers([other]).rpc(), "BadDelay");
    await expectErr(program.methods.initialize(new BN(0), new BN(60)).accountsPartial({ owner: other.publicKey }).signers([other]).rpc(), "ZeroAmount");
  });

  it("lets the owner withdraw up to the daily allowance, not a lamport more", async () => {
    const before = await bal(user.publicKey);
    await program.methods.withdraw(SOL(0.6)).accountsPartial({ owner: user.publicKey }).signers([user]).rpc();
    await program.methods.withdraw(SOL(0.4)).accountsPartial({ owner: user.publicKey }).signers([user]).rpc();
    assert.isAbove(await bal(user.publicKey), before + 0.99 * LAMPORTS_PER_SOL);
    await expectErr(program.methods.withdraw(new BN(1)).accountsPartial({ owner: user.publicKey }).signers([user]).rpc(), "OverDailyAllowance");
  });

  it("never lets anyone else take money out", async () => {
    // the stranger signs as "owner" of the user's vault: seeds/has_one must reject it
    await expectErr(
      program.methods.withdraw(SOL(0.1)).accountsPartial({ owner: stranger.publicKey, vault }).signers([stranger]).rpc(),
      "Constraint");
    await expectErr(program.methods.requestExit().accountsPartial({ owner: stranger.publicKey, vault }).signers([stranger]).rpc(), "Constraint");
  });

  it("tightens instantly, refuses to loosen through tighten", async () => {
    await program.methods.tighten(SOL(0.5), new BN(90)).accountsPartial({ owner: user.publicKey }).signers([user]).rpc();
    let v = await program.account.vault.fetch(vault);
    assert.equal(v.dailyAllowance.toString(), SOL(0.5).toString());
    assert.equal(v.delay.toNumber(), 90);
    await expectErr(program.methods.tighten(SOL(2), new BN(90)).accountsPartial({ owner: user.publicKey }).signers([user]).rpc(), "NotTighter");
    await expectErr(program.methods.tighten(SOL(0.5), new BN(60)).accountsPartial({ owner: user.publicKey }).signers([user]).rpc(), "NotTighter");
    // back to a 60 s delay for the rest of the test needs a request; instead keep 90 s and wait for it below
  });

  it("makes loosening and exit wait for the delay, and lets them be cancelled", async () => {
    await program.methods.requestChange(SOL(3), new BN(60)).accountsPartial({ owner: user.publicKey }).signers([user]).rpc();
    await expectErr(program.methods.applyChange().accountsPartial({ owner: user.publicKey }).signers([user]).rpc(), "TooEarly");
    await program.methods.cancelChange().accountsPartial({ owner: user.publicKey }).signers([user]).rpc();
    await expectErr(program.methods.applyChange().accountsPartial({ owner: user.publicKey }).signers([user]).rpc(), "NothingPending");

    await program.methods.requestChange(SOL(3), new BN(60)).accountsPartial({ owner: user.publicKey }).signers([user]).rpc();
    await program.methods.requestExit().accountsPartial({ owner: user.publicKey }).signers([user]).rpc();
    await expectErr(program.methods.exit().accountsPartial({ owner: user.publicKey }).signers([user]).rpc(), "TooEarly");

    await sleep(95_000); // the 90 s delay

    await program.methods.applyChange().accountsPartial({ owner: user.publicKey }).signers([user]).rpc();
    const v = await program.account.vault.fetch(vault);
    assert.equal(v.dailyAllowance.toString(), SOL(3).toString());
    assert.equal(v.delay.toNumber(), 60);

    const before = await bal(user.publicKey);
    await program.methods.exit().accountsPartial({ owner: user.publicKey }).signers([user]).rpc();
    assert.isNull(await conn.getAccountInfo(vault));
    assert.isAbove(await bal(user.publicKey), before + 3.9 * LAMPORTS_PER_SOL); // 5 - 1 withdrawn + rent back
  });
});
