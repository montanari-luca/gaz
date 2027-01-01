use argon2::{Algorithm, Argon2, Block, Params, Version};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use zeroize::{Zeroize, Zeroizing};

use crate::Error;

pub const KEY_BYTES: usize = 32;
pub const SALT_BYTES: usize = 16;
pub const SHORTEST_PASSWORD: usize = 8;
const LEAST_MEMORY: u32 = if cfg!(test) { 8 } else { 19 * 1024 };
const MOST_MEMORY: u32 = 256 * 1024;
const PASSES: std::ops::RangeInclusive<u32> = 1..=12;
const LANES: std::ops::RangeInclusive<u32> = 1..=4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    pub memory: u32,
    pub passes: u32,
    pub lanes: u32,
}

impl Default for Cost {
    fn default() -> Cost {
        Cost {
            memory: 64 * 1024,
            passes: 3,
            lanes: 1,
        }
    }
}

struct Memory(Vec<Block>);

impl Drop for Memory {
    fn drop(&mut self) {
        self.0.iter_mut().for_each(Zeroize::zeroize);
    }
}

pub fn acceptable(password: &str) -> bool {
    password.nfkc().count() >= SHORTEST_PASSWORD
}

pub fn stretch(
    password: &str,
    salt: &[u8; SALT_BYTES],
    cost: Cost,
) -> Result<Zeroizing<[u8; KEY_BYTES]>, Error> {
    if !(LEAST_MEMORY..=MOST_MEMORY).contains(&cost.memory)
        || !PASSES.contains(&cost.passes)
        || !LANES.contains(&cost.lanes)
    {
        return Err(Error::Format);
    }
    let params = Params::new(cost.memory, cost.passes, cost.lanes, Some(KEY_BYTES))
        .map_err(|_| Error::Format)?;
    let mut memory = Memory(vec![Block::default(); params.block_count()]);
    let normal: Zeroizing<String> = Zeroizing::new(password.nfkc().collect());
    let mut key = Zeroizing::new([0u8; KEY_BYTES]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(normal.as_bytes(), salt, &mut *key, &mut memory.0)
        .map_err(|_| Error::Format)?;
    Ok(key)
}
