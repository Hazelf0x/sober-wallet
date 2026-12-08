//! Sober Wallet: rules you set sober, kept when you're not.
//!
//! A daily loss limit you can't break. You put your trading SOL in a vault that only you can withdraw from, and only to
//! your own wallet. Rules you set while calm are enforced on-chain:
//!   - a daily allowance: at most `daily_allowance` lamports can leave the vault per UTC day;
//!   - tightening a rule (smaller allowance, longer delay) is instant;
//!   - loosening a rule, or taking everything out, only happens after `delay` seconds (e.g. 48 h), and can be cancelled.
//!
//! Trust model: there is no admin and no fee. Every instruction that moves lamports out sends them to `vault.owner`
//! and needs the owner's signature. The worst case is waiting: your SOL is always yours, just not all today.
//! After review the program's upgrade authority is meant to be revoked, so nobody (including its authors) can change it.
//!
//! Built for the Solana "Perps and Prediction Markets" hackathon, Dec 2026, by Ron (hazelfox) and Claude.

use anchor_lang::prelude::*;
use anchor_lang::system_program;

declare_id!("D9pNx818xefd2KdbXePsY4uos5Aa9SQksHc8AXPqphNK");

pub const DAY: i64 = 86_400;
/// Shortest allowed delay. 60 s makes a live demo possible; real users pick hours or days.
pub const MIN_DELAY: i64 = 60;
pub const MAX_DELAY: i64 = 30 * DAY;

#[program]
pub mod sober_wallet {
    use super::*;

    /// Create your vault with its first rules.
    pub fn initialize(ctx: Context<Initialize>, daily_allowance: u64, delay: i64) -> Result<()> {
        check_rules(daily_allowance, delay)?;
        let now = Clock::get()?.unix_timestamp;
        let v = &mut ctx.accounts.vault;
        v.owner = ctx.accounts.owner.key();
        v.daily_allowance = daily_allowance;
        v.delay = delay;
        v.day = now.div_euclid(DAY);
        v.spent_today = 0;
        v.pending_allowance = 0;
        v.pending_delay = 0;
        v.pending_at = 0;
        v.exit_at = 0;
        v.bump = ctx.bumps.vault;
        emit!(RulesChanged { owner: v.owner, daily_allowance, delay });
        Ok(())
    }

    /// Put SOL into the vault. Anyone may top up a vault; only the owner can ever take it out.
    pub fn deposit(ctx: Context<Deposit>, amount: u64) -> Result<()> {
        require!(amount > 0, SoberError::ZeroAmount);
        system_program::transfer(
            CpiContext::new(
                ctx.accounts.system_program.key(),
                system_program::Transfer {
                    from: ctx.accounts.payer.to_account_info(),
                    to: ctx.accounts.vault.to_account_info(),
                },
            ),
            amount,
        )?;
        Ok(())
    }

    /// Take up to today's remaining allowance out, to the owner's own wallet.
    pub fn withdraw(ctx: Context<OwnerOnly>, amount: u64) -> Result<()> {
        require!(amount > 0, SoberError::ZeroAmount);
        let now = Clock::get()?.unix_timestamp;
        let v = &mut ctx.accounts.vault;
        roll_day(v, now);
        let after = v.spent_today.checked_add(amount).ok_or(SoberError::Overflow)?;
        require!(after <= v.daily_allowance, SoberError::OverDailyAllowance);
        v.spent_today = after;
        move_out(&v.to_account_info(), &ctx.accounts.owner.to_account_info(), amount)?;
        emit!(Withdrawn { owner: v.owner, amount, spent_today: v.spent_today });
        Ok(())
    }

    /// Make the rules stricter, effective immediately: allowance can only go down, delay can only go up.
    pub fn tighten(ctx: Context<OwnerOnly>, daily_allowance: u64, delay: i64) -> Result<()> {
        check_rules(daily_allowance, delay)?;
        let v = &mut ctx.accounts.vault;
        require!(daily_allowance <= v.daily_allowance && delay >= v.delay, SoberError::NotTighter);
        v.daily_allowance = daily_allowance;
        v.delay = delay;
        emit!(RulesChanged { owner: v.owner, daily_allowance, delay });
        Ok(())
    }

    /// Ask for new rules (looser or not). They can be applied only after the current delay has passed.
    pub fn request_change(ctx: Context<OwnerOnly>, daily_allowance: u64, delay: i64) -> Result<()> {
        check_rules(daily_allowance, delay)?;
        let now = Clock::get()?.unix_timestamp;
        let v = &mut ctx.accounts.vault;
        v.pending_allowance = daily_allowance;
        v.pending_delay = delay;
        v.pending_at = now.checked_add(v.delay).ok_or(SoberError::Overflow)?;
        emit!(ChangeRequested { owner: v.owner, daily_allowance, delay, effective_at: v.pending_at });
        Ok(())
    }

    /// Apply a requested change once its waiting time is over.
    pub fn apply_change(ctx: Context<OwnerOnly>) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let v = &mut ctx.accounts.vault;
        require!(v.pending_at != 0, SoberError::NothingPending);
        require!(now >= v.pending_at, SoberError::TooEarly);
        v.daily_allowance = v.pending_allowance;
        v.delay = v.pending_delay;
        v.pending_allowance = 0;
        v.pending_delay = 0;
        v.pending_at = 0;
        emit!(RulesChanged { owner: v.owner, daily_allowance: v.daily_allowance, delay: v.delay });
        Ok(())
    }

    /// Changed your mind (good): drop the pending change.
    pub fn cancel_change(ctx: Context<OwnerOnly>) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        require!(v.pending_at != 0, SoberError::NothingPending);
        v.pending_allowance = 0;
        v.pending_delay = 0;
        v.pending_at = 0;
        Ok(())
    }

    /// Start the clock on taking everything out. After `delay`, `exit` closes the vault to the owner.
    pub fn request_exit(ctx: Context<OwnerOnly>) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let v = &mut ctx.accounts.vault;
        v.exit_at = now.checked_add(v.delay).ok_or(SoberError::Overflow)?;
        emit!(ExitRequested { owner: v.owner, effective_at: v.exit_at });
        Ok(())
    }

    pub fn cancel_exit(ctx: Context<OwnerOnly>) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        require!(v.exit_at != 0, SoberError::NothingPending);
        v.exit_at = 0;
        Ok(())
    }

    /// Close the vault and send every lamport (balance + rent) to the owner. Only after the exit delay.
    pub fn exit(ctx: Context<Exit>) -> Result<()> {
        let now = Clock::get()?.unix_timestamp;
        let v = &ctx.accounts.vault;
        require!(v.exit_at != 0, SoberError::NothingPending);
        require!(now >= v.exit_at, SoberError::TooEarly);
        emit!(Exited { owner: v.owner, amount: v.to_account_info().lamports() });
        Ok(()) // `close = owner` on the account sends everything to the owner
    }
}

fn check_rules(daily_allowance: u64, delay: i64) -> Result<()> {
    require!(daily_allowance > 0, SoberError::ZeroAmount);
    require!((MIN_DELAY..=MAX_DELAY).contains(&delay), SoberError::BadDelay);
    Ok(())
}

fn roll_day(v: &mut Vault, now: i64) {
    let today = now.div_euclid(DAY);
    if today != v.day {
        v.day = today;
        v.spent_today = 0;
    }
}

/// Move lamports out of the program-owned vault, never below its rent-exempt minimum.
fn move_out<'a>(vault: &AccountInfo<'a>, to: &AccountInfo<'a>, amount: u64) -> Result<()> {
    let min = Rent::get()?.minimum_balance(vault.data_len());
    let available = vault.lamports().saturating_sub(min);
    require!(amount <= available, SoberError::InsufficientFunds);
    **vault.try_borrow_mut_lamports()? -= amount;
    **to.try_borrow_mut_lamports()? += amount;
    Ok(())
}

#[account]
#[derive(InitSpace)]
pub struct Vault {
    pub owner: Pubkey,
    /// Lamports that may leave the vault per UTC day.
    pub daily_allowance: u64,
    /// Seconds a loosening change or an exit must wait.
    pub delay: i64,
    /// UTC day number (unix_time / 86400) that `spent_today` belongs to.
    pub day: i64,
    pub spent_today: u64,
    pub pending_allowance: u64,
    pub pending_delay: i64,
    /// Unix time a pending change may be applied; 0 = nothing pending.
    pub pending_at: i64,
    /// Unix time the vault may be closed; 0 = no exit requested.
    pub exit_at: i64,
    pub bump: u8,
}

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(init, payer = owner, space = 8 + Vault::INIT_SPACE, seeds = [b"vault", owner.key().as_ref()], bump)]
    pub vault: Account<'info, Vault>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct Deposit<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    #[account(mut, seeds = [b"vault", vault.owner.as_ref()], bump = vault.bump)]
    pub vault: Account<'info, Vault>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct OwnerOnly<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(mut, seeds = [b"vault", owner.key().as_ref()], bump = vault.bump, has_one = owner)]
    pub vault: Account<'info, Vault>,
}

#[derive(Accounts)]
pub struct Exit<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(mut, seeds = [b"vault", owner.key().as_ref()], bump = vault.bump, has_one = owner, close = owner)]
    pub vault: Account<'info, Vault>,
}

#[event]
pub struct RulesChanged { pub owner: Pubkey, pub daily_allowance: u64, pub delay: i64 }
#[event]
pub struct ChangeRequested { pub owner: Pubkey, pub daily_allowance: u64, pub delay: i64, pub effective_at: i64 }
#[event]
pub struct Withdrawn { pub owner: Pubkey, pub amount: u64, pub spent_today: u64 }
#[event]
pub struct ExitRequested { pub owner: Pubkey, pub effective_at: i64 }
#[event]
pub struct Exited { pub owner: Pubkey, pub amount: u64 }

#[error_code]
pub enum SoberError {
    #[msg("Amount must be more than zero")]
    ZeroAmount,
    #[msg("That would go over today's allowance")]
    OverDailyAllowance,
    #[msg("Delay must be between 60 seconds and 30 days")]
    BadDelay,
    #[msg("tighten can only lower the allowance or lengthen the delay; use request_change to loosen")]
    NotTighter,
    #[msg("Nothing pending")]
    NothingPending,
    #[msg("The waiting time is not over yet")]
    TooEarly,
    #[msg("Not enough SOL in the vault")]
    InsufficientFunds,
    #[msg("Arithmetic overflow")]
    Overflow,
}
