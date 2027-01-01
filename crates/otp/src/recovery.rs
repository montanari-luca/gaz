use zeroize::Zeroizing;

use crate::{base32, seal, Error};

const RANDOM_BYTES: usize = 24;
const GROUP: usize = 5;

pub struct RecoveryKey(Zeroizing<[u8; RANDOM_BYTES]>);

fn check_byte(random: &[u8]) -> u8 {
    let [first, ..] = seal::digest(random);
    first
}

impl RecoveryKey {
    pub(crate) fn new() -> Result<RecoveryKey, Error> {
        Ok(RecoveryKey(Zeroizing::new(seal::random()?)))
    }

    pub fn parse(text: &str) -> Result<RecoveryKey, Error> {
        let readable: Zeroizing<String> = Zeroizing::new(
            text.chars()
                .map(|c| match c {
                    '0' => 'O',
                    '1' => 'I',
                    '8' => 'B',
                    c => c,
                })
                .collect(),
        );
        let bytes = base32::decode(&readable).map_err(|_| Error::Format)?;
        let (random, check) = bytes
            .split_first_chunk::<RANDOM_BYTES>()
            .ok_or(Error::Format)?;
        if check != [check_byte(random)] {
            return Err(Error::Format);
        }
        Ok(RecoveryKey(Zeroizing::new(*random)))
    }

    pub fn text(&self) -> Zeroizing<String> {
        let mut bytes = Zeroizing::new(self.0.to_vec());
        bytes.push(check_byte(&*self.0));
        let plain = base32::encode(&bytes);
        let mut out = Zeroizing::new(String::with_capacity(plain.len() + plain.len() / GROUP));
        for (at, c) in plain.chars().enumerate() {
            if at > 0 && at % GROUP == 0 {
                out.push('-');
            }
            out.push(c);
        }
        out
    }

    pub(crate) fn wrapping_key(&self, vault: &str) -> Result<Zeroizing<[u8; 32]>, Error> {
        let mut wide = Zeroizing::new([0u8; 32]);
        wide.iter_mut()
            .zip(self.0.iter())
            .for_each(|(to, from)| *to = *from);
        seal::derive(&wide, vault, "recovery")
    }
}
