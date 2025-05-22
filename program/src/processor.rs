//! Program state processor

use {
    crate::{
        error::PoolError,
        instruction::PoolInstruction,
        state::{Decision, Pool, POOL_VERSION, OracleStatus},
    },
    borsh::BorshDeserialize,
    solana_program::{
        account_info::{next_account_info, AccountInfo},
        clock::{Clock, Slot},
        entrypoint::ProgramResult,
        msg,
        program::{invoke, invoke_signed},
        program_error::ProgramError,
        program_pack::{IsInitialized, Pack},
        pubkey::Pubkey,
        rent::Rent,
        sysvar::Sysvar,
    },
    spl_token::state::{Account, Mint},
    switchboard_solana::{AggregatorAccountData},
};

/// Program state handler.
pub struct Processor {}
impl Processor {
    /// Calculates the authority id by generating a program address.
    pub fn authority_id(
        program_id: &Pubkey,
        my_info: &Pubkey,
        bump_seed: u8,
    ) -> Result<Pubkey, ProgramError> {
        Pubkey::create_program_address(&[&my_info.to_bytes()[..32], &[bump_seed]], program_id)
            .map_err(|_| PoolError::InvalidAuthorityData.into())
    }

    /// Transfer tokens with authority
    #[allow(clippy::too_many_arguments)]
    pub fn transfer<'a>(
        token_program_id: AccountInfo<'a>,
        source_account: AccountInfo<'a>,
        destination_account: AccountInfo<'a>,
        program_authority_account: AccountInfo<'a>,
        user_authority_account: AccountInfo<'a>,
        amount: u64,
        pool_pub_key: &Pubkey,
        bump_seed: u8,
    ) -> ProgramResult {
        if program_authority_account.key == user_authority_account.key {
            let me_bytes = pool_pub_key.to_bytes();
            let authority_signature_seeds = [&me_bytes[..32], &[bump_seed]];
            let signers = &[&authority_signature_seeds[..]];

            invoke_signed(
                &spl_token::instruction::transfer(
                    token_program_id.key,
                    source_account.key,
                    destination_account.key,
                    program_authority_account.key,
                    &[program_authority_account.key],
                    amount,
                )
                .unwrap(),
                &[
                    token_program_id,
                    program_authority_account,
                    source_account,
                    destination_account,
                ],
                signers,
            )
        } else {
            invoke(
                &spl_token::instruction::transfer(
                    token_program_id.key,
                    source_account.key,
                    destination_account.key,
                    user_authority_account.key,
                    &[user_authority_account.key],
                    amount,
                )
                .unwrap(),
                &[
                    token_program_id,
                    user_authority_account,
                    source_account,
                    destination_account,
                ],
            )
        }
    }

    /// Mint tokens
    pub fn mint<'a>(
        token_program_id: AccountInfo<'a>,
        mint_account: AccountInfo<'a>,
        destination_account: AccountInfo<'a>,
        authority_account: AccountInfo<'a>,
        amount: u64,
        pool_pub_key: &Pubkey,
        bump_seed: u8,
    ) -> ProgramResult {
        let me_bytes = pool_pub_key.to_bytes();
        let authority_signature_seeds = [&me_bytes[..32], &[bump_seed]];
        let signers = &[&authority_signature_seeds[..]];

        invoke_signed(
            &spl_token::instruction::mint_to(
                token_program_id.key,
                mint_account.key,
                destination_account.key,
                authority_account.key,
                &[authority_account.key],
                amount,
            )
            .unwrap(),
            &[
                token_program_id,
                mint_account,
                destination_account,
                authority_account,
            ],
            signers,
        )
    }

    /// Burn tokens
    #[allow(clippy::too_many_arguments)]
    pub fn burn<'a>(
        token_program_id: AccountInfo<'a>,
        source_account: AccountInfo<'a>,
        mint_account: AccountInfo<'a>,
        program_authority_account: AccountInfo<'a>,
        user_authority_account: AccountInfo<'a>,
        amount: u64,
        pool_pub_key: &Pubkey,
        bump_seed: u8,
    ) -> ProgramResult {
        if program_authority_account.key == user_authority_account.key {
            let me_bytes = pool_pub_key.to_bytes();
            let authority_signature_seeds = [&me_bytes[..32], &[bump_seed]];
            let signers = &[&authority_signature_seeds[..]];

            invoke_signed(
                &spl_token::instruction::burn(
                    token_program_id.key,
                    source_account.key,
                    mint_account.key,
                    program_authority_account.key,
                    &[program_authority_account.key],
                    amount,
                )
                .unwrap(),
                &[
                    token_program_id,
                    program_authority_account,
                    source_account,
                    mint_account,
                ],
                signers,
            )
        } else {
            invoke(
                &spl_token::instruction::burn(
                    token_program_id.key,
                    source_account.key,
                    mint_account.key,
                    user_authority_account.key,
                    &[user_authority_account.key],
                    amount,
                )
                .unwrap(),
                &[
                    token_program_id,
                    user_authority_account,
                    source_account,
                    mint_account,
                ],
            )
        }
    }

    /// Initialize the pool
    pub fn process_init_pool(
        program_id: &Pubkey,
        accounts: &[AccountInfo],
        mint_end_slot: Slot,
        decide_end_slot: Slot,
        bump_seed: u8,
    ) -> ProgramResult {
        let account_info_iter = &mut accounts.iter();
        let pool_account_info = next_account_info(account_info_iter)?;
        let authority_info = next_account_info(account_info_iter)?;
        let decider_info = next_account_info(account_info_iter)?;
        let deposit_token_mint_info = next_account_info(account_info_iter)?;
        let deposit_account_info = next_account_info(account_info_iter)?;
        let token_pass_mint_info = next_account_info(account_info_iter)?;
        let token_fail_mint_info = next_account_info(account_info_iter)?;
        let rent_info = next_account_info(account_info_iter)?;
        let rent = &Rent::from_account_info(rent_info)?;
        let token_program_info = next_account_info(account_info_iter)?;

        let mut pool = Pool::try_from_slice(&pool_account_info.data.borrow())?;
        // Pool account should not be already initialized
        if pool.is_initialized() {
            return Err(PoolError::AlreadyInUse.into());
        }

        // Check if pool account is rent-exempt
        if !rent.is_exempt(pool_account_info.lamports(), pool_account_info.data_len()) {
            return Err(PoolError::NotRentExempt.into());
        }

        // Check if deposit token's mint owner is token program
        if deposit_token_mint_info.owner != token_program_info.key {
            return Err(PoolError::InvalidTokenMint.into());
        }

        // Check if deposit token mint is initialized
        let deposit_token_mint = Mint::unpack(&deposit_token_mint_info.data.borrow())?;

        // Check if bump seed is correct
        let authority = Self::authority_id(program_id, pool_account_info.key, bump_seed)?;
        if &authority != authority_info.key {
            return Err(PoolError::InvalidAuthorityAccount.into());
        }

        let deposit_account = Account::unpack_unchecked(&deposit_account_info.data.borrow())?;
        if deposit_account.is_initialized() {
            return Err(PoolError::DepositAccountInUse.into());
        }

        let token_pass = Mint::unpack_unchecked(&token_pass_mint_info.data.borrow())?;
        if token_pass.is_initialized() {
            return Err(PoolError::TokenMintInUse.into());
        }

        let token_fail = Mint::unpack_unchecked(&token_fail_mint_info.data.borrow())?;
        if token_fail.is_initialized() {
            return Err(PoolError::TokenMintInUse.into());
        }

        invoke(
            &spl_token::instruction::initialize_account(
                token_program_info.key,
                deposit_account_info.key,
                deposit_token_mint_info.key,
                authority_info.key,
            )
            .unwrap(),
            &[
                token_program_info.clone(),
                deposit_account_info.clone(),
                deposit_token_mint_info.clone(),
                authority_info.clone(),
                rent_info.clone(),
            ],
        )?;

        invoke(
            &spl_token::instruction::initialize_mint(
                &spl_token::id(),
                token_pass_mint_info.key,
                authority_info.key,
                None,
                deposit_token_mint.decimals,
            )
            .unwrap(),
            &[
                token_program_info.clone(),
                token_pass_mint_info.clone(),
                rent_info.clone(),
            ],
        )?;

        invoke(
            &spl_token::instruction::initialize_mint(
                &spl_token::id(),
                token_fail_mint_info.key,
                authority_info.key,
                None,
                deposit_token_mint.decimals,
            )
            .unwrap(),
            &[
                token_program_info.clone(),
                token_fail_mint_info.clone(),
                rent_info.clone(),
            ],
        )?;

        pool.version = POOL_VERSION;
        pool.bump_seed = bump_seed;
        pool.token_program_id = *token_program_info.key;
        pool.deposit_account = *deposit_account_info.key;
        pool.token_pass_mint = *token_pass_mint_info.key;
        pool.token_fail_mint = *token_fail_mint_info.key;
        pool.decider = *decider_info.key;
        pool.mint_end_slot = mint_end_slot;
        pool.decide_end_slot = decide_end_slot;
        pool.decision = Decision::Undecided;

        borsh::to_writer(&mut pool_account_info.data.borrow_mut()[..], &pool).map_err(|e| e.into())
    }

    /// Process Deposit instruction
    pub fn process_deposit(
        program_id: &Pubkey,
        accounts: &[AccountInfo],
        amount: u64,
    ) -> ProgramResult {
        let account_info_iter = &mut accounts.iter();
        let pool_account_info = next_account_info(account_info_iter)?;
        let authority_account_info = next_account_info(account_info_iter)?;
        let user_transfer_authority_info = next_account_info(account_info_iter)?;
        let user_token_account_info = next_account_info(account_info_iter)?;
        let pool_deposit_token_account_info = next_account_info(account_info_iter)?;
        let token_pass_mint_info = next_account_info(account_info_iter)?;
        let token_fail_mint_info = next_account_info(account_info_iter)?;
        let token_pass_destination_account_info = next_account_info(account_info_iter)?;
        let token_fail_destination_account_info = next_account_info(account_info_iter)?;
        let clock_info = next_account_info(account_info_iter)?;
        let clock = &Clock::from_account_info(clock_info)?;
        let token_program_id_info = next_account_info(account_info_iter)?;

        let pool = Pool::try_from_slice(&pool_account_info.data.borrow())?;

        if amount == 0 {
            return Err(PoolError::InvalidAmount.into());
        }

        let authority_pub_key =
            Self::authority_id(program_id, pool_account_info.key, pool.bump_seed)?;
        if *authority_account_info.key != authority_pub_key {
            return Err(PoolError::InvalidAuthorityAccount.into());
        }

        let current_slot = clock.slot;
        
        // Check if this is an oracle-based pool
        let is_oracle_based = pool.oracle_feed.is_some();
        
        // Check deposit availability based on pool type
        if (!is_oracle_based && current_slot > pool.mint_end_slot) || 
           (is_oracle_based && current_slot > pool.mint_end_slot) {
            return Err(PoolError::InvalidSlotForDeposit.into());
        }

        // Transfer tokens from user to pool
        Self::transfer(
            token_program_id_info.clone(),
            user_token_account_info.clone(),
            pool_deposit_token_account_info.clone(),
            authority_account_info.clone(),
            user_transfer_authority_info.clone(),
            amount,
            pool_account_info.key,
            pool.bump_seed,
        )?;

        // Mint PASS token
        Self::mint(
            token_program_id_info.clone(),
            token_pass_mint_info.clone(),
            token_pass_destination_account_info.clone(),
            authority_account_info.clone(),
            amount,
            pool_account_info.key,
            pool.bump_seed,
        )?;

        // Mint FAIL token
        Self::mint(
            token_program_id_info.clone(),
            token_fail_mint_info.clone(),
            token_fail_destination_account_info.clone(),
            authority_account_info.clone(),
            amount,
            pool_account_info.key,
            pool.bump_seed,
        )?;

        Ok(())
    }

    /// Calculate the current oracle status and price deviation
    pub fn calculate_oracle_status(
        oracle_feed_info: &AccountInfo,
        pool: &Pool,
    ) -> Result<OracleStatus, ProgramError> {
        // Make sure this is an oracle-based pool
        if pool.oracle_feed.is_none() || pool.oracle_init_value.is_none() || 
           pool.oracle_change_amount.is_none() {
            return Err(PoolError::NotOracleBased.into());
        }

        // Get the current price from the oracle
        let agg_account = AggregatorAccountData::new(oracle_feed_info)?;
        let current_value: f64 = agg_account.get_result()?.try_into()?;
        
        // Calculate how far we've moved toward the target
        let initial_value = pool.oracle_init_value.unwrap();
        let target_change = pool.oracle_change_amount.unwrap();
        
        // Calculate the percentage of target reached
        let current_change = current_value - initial_value;
        let deviation_percentage = if target_change > 0.0 {
            // For positive target changes (price increase)
            (current_change / target_change).min(1.0).max(0.0) * 100.0
        } else {
            // For negative target changes (price decrease)
            (current_change / target_change).max(1.0).min(0.0) * 100.0
        };
        
        Ok(OracleStatus {
            current_value,
            initial_value,
            target_change_amount: target_change,
            deviation_percentage,
        })
    }

    /// Process GetOracleStatus instruction
    pub fn process_get_oracle_status(
        _program_id: &Pubkey,
        accounts: &[AccountInfo],
    ) -> ProgramResult {
        let account_info_iter = &mut accounts.iter();
        let pool_account_info = next_account_info(account_info_iter)?;
        let oracle_feed_info = next_account_info(account_info_iter)?;
        let clock_info = next_account_info(account_info_iter)?;
        let clock = &Clock::from_account_info(clock_info)?;

        // Load pool data
        let pool = Pool::try_from_slice(&pool_account_info.data.borrow())?;
        
        // Verify this is an oracle-based pool
        if pool.oracle_feed.is_none() {
            return Err(PoolError::NotOracleBased.into());
        }

        // Verify that the oracle feed account matches what's stored in the pool
        if *oracle_feed_info.key != pool.oracle_feed.unwrap() {
            return Err(PoolError::InvalidOracleFeed.into());
        }

        // Calculate current oracle status
        let status = Self::calculate_oracle_status(oracle_feed_info, &pool)?;
        
        // Log the current status (in a real implementation, you might want to return this data)
        msg!("Oracle status - Current: {}, Initial: {}, Target Change: {}, Deviation: {}%",
            status.current_value, status.initial_value, status.target_change_amount, status.deviation_percentage);
        
        Ok(())
    }

    /// Process Withdraw instruction with dynamic pricing for oracle pools
    pub fn process_withdraw(
        program_id: &Pubkey,
        accounts: &[AccountInfo],
        amount: u64,
    ) -> ProgramResult {
        let account_info_iter = &mut accounts.iter();
        let pool_account_info = next_account_info(account_info_iter)?;
        let authority_account_info = next_account_info(account_info_iter)?;
        let user_transfer_authority_info = next_account_info(account_info_iter)?;
        let pool_deposit_token_account_info = next_account_info(account_info_iter)?;
        let token_pass_user_account_info = next_account_info(account_info_iter)?;
        let token_fail_user_account_info = next_account_info(account_info_iter)?;
        let token_pass_mint_info = next_account_info(account_info_iter)?;
        let token_fail_mint_info = next_account_info(account_info_iter)?;
        let user_token_destination_account_info = next_account_info(account_info_iter)?;
        let clock_info = next_account_info(account_info_iter)?;
        let clock = &Clock::from_account_info(clock_info)?;
        let token_program_id_info = next_account_info(account_info_iter)?;

        if amount == 0 {
            return Err(PoolError::InvalidAmount.into());
        }

        let user_pass_token_account = Account::unpack(&token_pass_user_account_info.data.borrow())?;
        let user_fail_token_account = Account::unpack(&token_fail_user_account_info.data.borrow())?;

        let pool = Pool::try_from_slice(&pool_account_info.data.borrow())?;

        if pool.token_pass_mint != *token_pass_mint_info.key {
            return Err(PoolError::InvalidTokenMint.into());
        }
        if pool.token_fail_mint != *token_fail_mint_info.key {
            return Err(PoolError::InvalidTokenMint.into());
        }
        let authority_pub_key =
            Self::authority_id(program_id, pool_account_info.key, pool.bump_seed)?;
        if *authority_account_info.key != authority_pub_key {
            return Err(PoolError::InvalidAuthorityAccount.into());
        }

        // Check if this is an oracle-based pool
        let is_oracle_based = pool.oracle_feed.is_some();

        match pool.decision {
            Decision::Pass => {
                // Burn PASS tokens
                Self::burn(
                    token_program_id_info.clone(),
                    token_pass_user_account_info.clone(),
                    token_pass_mint_info.clone(),
                    authority_account_info.clone(),
                    user_transfer_authority_info.clone(),
                    amount,
                    pool_account_info.key,
                    pool.bump_seed,
                )?;

                // Transfer deposit tokens from pool deposit account to user destination account
                Self::transfer(
                    token_program_id_info.clone(),
                    pool_deposit_token_account_info.clone(),
                    user_token_destination_account_info.clone(),
                    authority_account_info.clone(),
                    authority_account_info.clone(),
                    amount,
                    pool_account_info.key,
                    pool.bump_seed,
                )?;
            }
            Decision::Fail => {
                // Burn FAIL tokens
                Self::burn(
                    token_program_id_info.clone(),
                    token_fail_user_account_info.clone(),
                    token_fail_mint_info.clone(),
                    authority_account_info.clone(),
                    user_transfer_authority_info.clone(),
                    amount,
                    pool_account_info.key,
                    pool.bump_seed,
                )?;

                // Transfer deposit tokens from pool deposit account to user destination account
                Self::transfer(
                    token_program_id_info.clone(),
                    pool_deposit_token_account_info.clone(),
                    user_token_destination_account_info.clone(),
                    authority_account_info.clone(),
                    authority_account_info.clone(),
                    amount,
                    pool_account_info.key,
                    pool.bump_seed,
                )?;
            }
            Decision::Undecided => {
                let current_slot = clock.slot;
                
                // For traditional pools, behavior remains the same
                if !is_oracle_based {
                if current_slot < pool.mint_end_slot || current_slot > pool.decide_end_slot {
                    let possible_withdraw_amount = amount
                        .min(user_pass_token_account.amount)
                        .min(user_fail_token_account.amount);

                    // Burn PASS tokens
                    Self::burn(
                        token_program_id_info.clone(),
                        token_pass_user_account_info.clone(),
                        token_pass_mint_info.clone(),
                        authority_account_info.clone(),
                        user_transfer_authority_info.clone(),
                        possible_withdraw_amount,
                        pool_account_info.key,
                        pool.bump_seed,
                    )?;

                    // Burn FAIL tokens
                    Self::burn(
                        token_program_id_info.clone(),
                        token_fail_user_account_info.clone(),
                        token_fail_mint_info.clone(),
                        authority_account_info.clone(),
                        user_transfer_authority_info.clone(),
                        amount,
                        pool_account_info.key,
                        pool.bump_seed,
                    )?;

                    // Transfer deposit tokens from pool deposit account to user destination account
                    Self::transfer(
                        token_program_id_info.clone(),
                        pool_deposit_token_account_info.clone(),
                        user_token_destination_account_info.clone(),
                        authority_account_info.clone(),
                        authority_account_info.clone(),
                        amount,
                        pool_account_info.key,
                        pool.bump_seed,
                    )?;
                } else {
                    return Err(PoolError::NoDecisionMadeYet.into());
                    }
                } 
                // For oracle-based pools, we need to dynamically price the tokens 
                else {
                    // If we're still in the minting phase, allow normal withdrawal
                    if current_slot < pool.mint_end_slot {
                        let possible_withdraw_amount = amount
                            .min(user_pass_token_account.amount)
                            .min(user_fail_token_account.amount);

                        // Burn PASS tokens
                        Self::burn(
                            token_program_id_info.clone(),
                            token_pass_user_account_info.clone(),
                            token_pass_mint_info.clone(),
                            authority_account_info.clone(),
                            user_transfer_authority_info.clone(),
                            possible_withdraw_amount,
                            pool_account_info.key,
                            pool.bump_seed,
                        )?;

                        // Burn FAIL tokens
                        Self::burn(
                            token_program_id_info.clone(),
                            token_fail_user_account_info.clone(),
                            token_fail_mint_info.clone(),
                            authority_account_info.clone(),
                            user_transfer_authority_info.clone(),
                            amount,
                            pool_account_info.key,
                            pool.bump_seed,
                        )?;

                        // Transfer deposit tokens from pool deposit account to user destination account
                        Self::transfer(
                            token_program_id_info.clone(),
                            pool_deposit_token_account_info.clone(),
                            user_token_destination_account_info.clone(),
                            authority_account_info.clone(),
                            authority_account_info.clone(),
                            amount,
                            pool_account_info.key,
                            pool.bump_seed,
                        )?;
                    } else {
                        // Check if there's an oracle_feed_info in the account list
                        let oracle_feed_info = if accounts.len() > 12 {
                            Some(accounts[12].clone())
                        } else {
                            None
                        };
                        
                        // If we don't have the oracle feed, we can't proceed
                        if oracle_feed_info.is_none() {
                            return Err(PoolError::InvalidOracleFeed.into());
                        }
                        
                        // Calculate current oracle deviation percentage
                        let oracle_status = Self::calculate_oracle_status(&oracle_feed_info.unwrap(), &pool)?;
                        let deviation_pct = oracle_status.deviation_percentage / 100.0; // Convert to 0-1 range
                        
                        // Calculate how much to redeem based on the token type
                        // For PASS tokens, value increases as the target is approached (deviation_pct)
                        // For FAIL tokens, value decreases as the target is approached (1 - deviation_pct)
                        
                        if user_pass_token_account.amount > 0 {
                            // Calculate redemption amount based on deviation percentage
                            let pass_redemption_amount = ((amount as f64) * deviation_pct) as u64;
                            
                            if pass_redemption_amount > 0 {
                                // Burn PASS tokens
                                Self::burn(
                                    token_program_id_info.clone(),
                                    token_pass_user_account_info.clone(),
                                    token_pass_mint_info.clone(),
                                    authority_account_info.clone(),
                                    user_transfer_authority_info.clone(),
                                    amount,
                                    pool_account_info.key,
                                    pool.bump_seed,
                                )?;
                                
                                // Transfer calculated amount based on deviation
                                Self::transfer(
                                    token_program_id_info.clone(),
                                    pool_deposit_token_account_info.clone(),
                                    user_token_destination_account_info.clone(),
                                    authority_account_info.clone(),
                                    authority_account_info.clone(),
                                    pass_redemption_amount,
                                    pool_account_info.key,
                                    pool.bump_seed,
                                )?;
                                
                                msg!("PASS token redemption: {} tokens at {}% value = {} payout", 
                                    amount, deviation_pct * 100.0, pass_redemption_amount);
                            } else {
                                msg!("PASS token value too low for redemption");
                            }
                        }
                        
                        if user_fail_token_account.amount > 0 {
                            // Calculate redemption amount based on inverse deviation percentage
                            let fail_redemption_amount = ((amount as f64) * (1.0 - deviation_pct)) as u64;
                            
                            if fail_redemption_amount > 0 {
                                // Burn FAIL tokens
                                Self::burn(
                                    token_program_id_info.clone(),
                                    token_fail_user_account_info.clone(),
                                    token_fail_mint_info.clone(),
                                    authority_account_info.clone(),
                                    user_transfer_authority_info.clone(),
                                    amount,
                                    pool_account_info.key,
                                    pool.bump_seed,
                                )?;
                                
                                // Transfer calculated amount based on deviation
                                Self::transfer(
                                    token_program_id_info.clone(),
                                    pool_deposit_token_account_info.clone(),
                                    user_token_destination_account_info.clone(),
                                    authority_account_info.clone(),
                                    authority_account_info.clone(),
                                    fail_redemption_amount,
                                    pool_account_info.key,
                                    pool.bump_seed,
                                )?;
                                
                                msg!("FAIL token redemption: {} tokens at {}% value = {} payout", 
                                    amount, (1.0 - deviation_pct) * 100.0, fail_redemption_amount);
                            } else {
                                msg!("FAIL token value too low for redemption");
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Process Decide instruction
    pub fn process_decide(
        _program_id: &Pubkey,
        accounts: &[AccountInfo],
        decision: bool,
    ) -> ProgramResult {
        let account_info_iter = &mut accounts.iter();
        let pool_account_info = next_account_info(account_info_iter)?;
        let decider_account_info = next_account_info(account_info_iter)?;
        let clock_info = next_account_info(account_info_iter)?;
        let clock = &Clock::from_account_info(clock_info)?;

        let mut pool = Pool::try_from_slice(&pool_account_info.data.borrow())?;

        if *decider_account_info.key != pool.decider {
            return Err(PoolError::WrongDeciderAccount.into());
        }

        if !decider_account_info.is_signer {
            return Err(PoolError::SignatureMissing.into());
        }

        if pool.decision != Decision::Undecided {
            return Err(PoolError::DecisionAlreadyMade.into());
        }

        let current_slot = clock.slot;
        if current_slot < pool.mint_end_slot || current_slot > pool.decide_end_slot {
            return Err(PoolError::InvalidSlotForDecision.into());
        }

        pool.decision = if decision {
            Decision::Pass
        } else {
            Decision::Fail
        };

        borsh::to_writer(&mut pool_account_info.data.borrow_mut()[..], &pool).map_err(|e| e.into())
    }

    /// Process initialize oracle pool
    #[allow(clippy::too_many_arguments)]
    pub fn process_init_pool_with_oracle(
        program_id: &Pubkey,
        accounts: &[AccountInfo],
        mint_end_slot: Slot,
        resolution_unix_timestamp: i64,
        bump_seed: u8,
        oracle_change_amount: f64,
    ) -> ProgramResult {
        let account_info_iter = &mut accounts.iter();
        let pool_account_info = next_account_info(account_info_iter)?;
        let authority_info = next_account_info(account_info_iter)?;
        let oracle_feed_info = next_account_info(account_info_iter)?;
        let deposit_token_mint_info = next_account_info(account_info_iter)?;
        let deposit_account_info = next_account_info(account_info_iter)?;
        let token_pass_mint_info = next_account_info(account_info_iter)?;
        let token_fail_mint_info = next_account_info(account_info_iter)?;
        let rent_info = next_account_info(account_info_iter)?;
        let token_program_id_info = next_account_info(account_info_iter)?;
        let clock_info = next_account_info(account_info_iter)?;
        let clock = &Clock::from_account_info(clock_info)?;
        
        // Check if pool account is already initialized
        if pool_account_info.owner != program_id {
            return Err(ProgramError::IncorrectProgramId);
        }
        let mut pool_data = Pool::try_from_slice(&pool_account_info.data.borrow())?;
        if pool_data.is_initialized() {
            return Err(PoolError::AlreadyInUse.into());
        }

        // Verify the oracle feed account
        // We don't need to fully deserialize the account as we just need to check
        // if it exists and store its pubkey for later resolution
        if oracle_feed_info.data_is_empty() {
            return Err(PoolError::InvalidOracleFeed.into());
        }

        // Try to get the oracle value that will be the baseline
        let agg_account = AggregatorAccountData::new(oracle_feed_info)?;
        let current_value: f64 = agg_account.get_result()?.try_into()?;
        
        // Get the authority pubkey for this pool
        let authority_pubkey = Self::authority_id(program_id, pool_account_info.key, bump_seed)?;
        
        if authority_pubkey != *authority_info.key {
            return Err(PoolError::InvalidAuthorityAccount.into());
        }

        // Check if deposit account is already in use
        let deposit_account = Account::unpack_unchecked(&deposit_account_info.data.borrow())?;
        if deposit_account.is_initialized() {
            return Err(PoolError::DepositAccountInUse.into());
        }

        // Check if token_pass_mint is already in use
        let token_pass_mint = Mint::unpack_unchecked(&token_pass_mint_info.data.borrow())?;
        if token_pass_mint.is_initialized() {
            return Err(PoolError::TokenMintInUse.into());
        }

        // Check if token_fail_mint is already in use
        let token_fail_mint = Mint::unpack_unchecked(&token_fail_mint_info.data.borrow())?;
        if token_fail_mint.is_initialized() {
            return Err(PoolError::TokenMintInUse.into());
        }

        // Check if deposit token mint is initialized
        let deposit_token_mint = Mint::unpack_unchecked(&deposit_token_mint_info.data.borrow())?;
        if !deposit_token_mint.is_initialized() {
            return Err(PoolError::InvalidTokenMint.into());
        }

        // Initialize the pool state
        pool_data = Pool {
            version: POOL_VERSION,
            bump_seed,
            token_program_id: *token_program_id_info.key,
            deposit_account: *deposit_account_info.key,
            token_pass_mint: *token_pass_mint_info.key,
            token_fail_mint: *token_fail_mint_info.key,
            decider: Pubkey::default(), // No human decider in oracle-based pools
            mint_end_slot,
            decide_end_slot: 0, // Not used in oracle-based pools
            decision: Decision::Undecided,
            oracle_feed: Some(*oracle_feed_info.key),
            oracle_init_value: Some(current_value),
            oracle_change_amount: Some(oracle_change_amount),
            oracle_resolution_timestamp: Some(resolution_unix_timestamp),
        };

        // Add initialization data to data account
        borsh::to_writer(&mut pool_account_info.data.borrow_mut()[..], &pool_data)?;
        
        // Initialize the deposit token account
        Self::create_token_account(
            token_program_id_info.clone(),
            deposit_account_info.clone(),
            deposit_token_mint_info.clone(),
            authority_info.clone(),
            rent_info.clone(),
            pool_account_info.key,
            bump_seed,
        )?;

        // Initialize the Pass and Fail token mints
        Self::create_mint(
            token_program_id_info.clone(),
            token_pass_mint_info.clone(),
            authority_info.clone(),
            rent_info.clone(),
            pool_account_info.key,
            bump_seed,
        )?;

        Self::create_mint(
            token_program_id_info.clone(),
            token_fail_mint_info.clone(),
            authority_info.clone(),
            rent_info.clone(),
            pool_account_info.key,
            bump_seed,
        )?;

        // Successfully initialized oracle-based pool
        msg!("Initialized oracle-based pool with initial value: {}", current_value);
        msg!("Oracle change threshold: {}", oracle_change_amount);
        msg!("Resolution timestamp: {}", resolution_unix_timestamp);
        
        Ok(())
    }

    /// Process oracle resolution
    pub fn process_resolve_with_oracle(
        program_id: &Pubkey,
        accounts: &[AccountInfo],
    ) -> ProgramResult {
        let account_info_iter = &mut accounts.iter();
        let pool_account_info = next_account_info(account_info_iter)?;
        let authority_info = next_account_info(account_info_iter)?;
        let oracle_feed_info = next_account_info(account_info_iter)?;
        let clock_info = next_account_info(account_info_iter)?;
        let clock = &Clock::from_account_info(clock_info)?;

        // Load pool data
        let mut pool = Pool::try_from_slice(&pool_account_info.data.borrow())?;
        
        // Verify this is an oracle-based pool
        if pool.oracle_feed.is_none() || pool.oracle_init_value.is_none() || 
           pool.oracle_change_amount.is_none() || pool.oracle_resolution_timestamp.is_none() {
            return Err(PoolError::NotOracleBased.into());
        }

        // Check if pool already has a decision
        if pool.decision != Decision::Undecided {
            return Err(PoolError::OracleAlreadyResolved.into());
        }

        // Get the authority pubkey for this pool
        let authority_pubkey = Self::authority_id(program_id, pool_account_info.key, pool.bump_seed)?;
        if authority_pubkey != *authority_info.key {
            return Err(PoolError::InvalidAuthorityAccount.into());
        }

        // Verify that the oracle feed account matches what's stored in the pool
        if *oracle_feed_info.key != pool.oracle_feed.unwrap() {
            return Err(PoolError::InvalidOracleFeed.into());
        }

        // Check if it's time to resolve
        let current_timestamp = clock.unix_timestamp;
        let resolution_timestamp = pool.oracle_resolution_timestamp.unwrap();
        if current_timestamp < resolution_timestamp {
            return Err(PoolError::OracleResolutionTimeNotReached.into());
        }

        // Get the current value from the oracle
        let agg_account = AggregatorAccountData::new(oracle_feed_info)?;
        
        // Check if the feed is stale (more than 5 minutes old)
        agg_account.check_staleness(current_timestamp, 300)
            .map_err(|_| PoolError::StaleOracleFeed)?;
            
        let current_value: f64 = agg_account.get_result()?.try_into()?;
        let initial_value = pool.oracle_init_value.unwrap();
        let change_threshold = pool.oracle_change_amount.unwrap();

        // Determine if the final value is higher by at least the threshold (pass) 
        // or lower/same (fail)
        let diff = current_value - initial_value;
        
        msg!("Initial value: {}", initial_value);
        msg!("Current value: {}", current_value);
        msg!("Difference: {}", diff);
        msg!("Change threshold: {}", change_threshold);
        
        if diff >= change_threshold {
            pool.decision = Decision::Pass;
            msg!("Oracle resolution: PASS");
        } else {
            pool.decision = Decision::Fail;
            msg!("Oracle resolution: FAIL");
        }

        // Save the updated pool data
        borsh::to_writer(&mut pool_account_info.data.borrow_mut()[..], &pool)?;

        Ok(())
    }

    /// Processes an instruction
    pub fn process_instruction(
        program_id: &Pubkey,
        accounts: &[AccountInfo],
        input: &[u8],
    ) -> ProgramResult {
        let instruction = PoolInstruction::try_from_slice(input)?;
        match instruction {
            PoolInstruction::InitPool(init_args) => {
                msg!("Instruction: InitPool");
                Self::process_init_pool(
                    program_id,
                    accounts,
                    init_args.mint_end_slot,
                    init_args.decide_end_slot,
                    init_args.bump_seed,
                )
            }
            PoolInstruction::Deposit(amount) => {
                msg!("Instruction: Deposit");
                Self::process_deposit(program_id, accounts, amount)
            }
            PoolInstruction::Withdraw(amount) => {
                msg!("Instruction: Withdraw");
                Self::process_withdraw(program_id, accounts, amount)
            }
            PoolInstruction::Decide(decision) => {
                msg!("Instruction: Decide");
                Self::process_decide(program_id, accounts, decision)
            }
            PoolInstruction::InitPoolWithOracle(init_args) => {
                msg!("Instruction: InitPoolWithOracle");
                Self::process_init_pool_with_oracle(
                    program_id,
                    accounts,
                    init_args.mint_end_slot,
                    init_args.resolution_unix_timestamp,
                    init_args.bump_seed,
                    init_args.oracle_change_amount,
                )
            }
            PoolInstruction::ResolvePoolWithOracle => {
                msg!("Instruction: ResolvePoolWithOracle");
                Self::process_resolve_with_oracle(program_id, accounts)
            }
            PoolInstruction::GetOracleStatus => {
                msg!("Instruction: GetOracleStatus");
                Self::process_get_oracle_status(program_id, accounts)
            }
        }
    }
}
