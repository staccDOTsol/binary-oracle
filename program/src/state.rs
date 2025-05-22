//! State transition types

use {
    borsh::{BorshDeserialize, BorshSerialize},
    solana_program::pubkey::Pubkey,
};

/// Uninitialized version value, all instances are at least version 1
pub const UNINITIALIZED_VERSION: u8 = 0;
/// Initialized pool version
pub const POOL_VERSION: u8 = 1;

/// Oracle status with price deviation information
#[derive(BorshSerialize, BorshDeserialize, PartialEq, Debug, Clone)]
pub struct OracleStatus {
    /// Current oracle value
    pub current_value: f64,
    /// Initial oracle value at pool creation
    pub initial_value: f64,
    /// Target change amount
    pub target_change_amount: f64,
    /// Current deviation percentage (0-100)
    /// 0 means no movement towards target, 100 means reached or exceeded target
    pub deviation_percentage: f64,
}

/// Program states.
#[repr(C)]
#[derive(BorshSerialize, BorshDeserialize, PartialEq, Debug, Clone)]
pub struct Pool {
    /// Initialized state.
    pub version: u8,

    /// Nonce used in program address.
    pub bump_seed: u8,

    /// Program ID of the tokens
    pub token_program_id: Pubkey,

    /// Account to deposit into
    pub deposit_account: Pubkey,

    /// Mint information for token Pass
    pub token_pass_mint: Pubkey,

    /// Mint information for token Fail
    pub token_fail_mint: Pubkey,

    /// decider key
    pub decider: Pubkey,

    /// mint end slot
    pub mint_end_slot: u64,

    /// decide end slot
    pub decide_end_slot: u64,

    /// decision status
    pub decision: Decision,

    /// oracle feed pubkey (optional)
    pub oracle_feed: Option<Pubkey>,

    /// baseline value from oracle at initialization time
    pub oracle_init_value: Option<f64>,

    /// oracle value threshold amount to change by
    pub oracle_change_amount: Option<f64>,

    /// oracle resolution timestamp
    pub oracle_resolution_timestamp: Option<i64>,
}

/// Decision status
#[derive(BorshSerialize, BorshDeserialize, PartialEq, Debug, Clone)]
pub enum Decision {
    /// Decision was not made
    Undecided,
    /// Decision set at Pass
    Pass,
    /// Decision set at Fail
    Fail,
}

impl Pool {
    /// Length serialized data
    pub const LEN: usize = 300; // Increased to accommodate new fields

    /// Check if Pool already initialized
    pub fn is_initialized(&self) -> bool {
        self.version != UNINITIALIZED_VERSION
    }
}

mod test {
    #[cfg(test)]
    use super::*;

    #[test]
    pub fn test_pool_pack_unpack() {
        let p = Pool {
            version: 1,
            bump_seed: 2,
            token_program_id: Pubkey::new_unique(),
            deposit_account: Pubkey::new_unique(),
            token_pass_mint: Pubkey::new_unique(),
            token_fail_mint: Pubkey::new_unique(),
            decider: Pubkey::new_unique(),
            mint_end_slot: 433,
            decide_end_slot: 5546,
            decision: Decision::Fail,
            oracle_feed: None,
            oracle_init_value: None,
            oracle_change_amount: None,
            oracle_resolution_timestamp: None,
        };

        let packed = borsh::to_vec(&p).unwrap();

        let unpacked = Pool::try_from_slice(packed.as_slice()).unwrap();

        assert_eq!(p, unpacked);
    }
}
