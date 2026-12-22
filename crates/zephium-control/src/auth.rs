use crate::wire::Error;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

#[derive(Clone, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Token(String);
const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
impl TryFrom<String> for Token {
    type Error = Error;
    fn try_from(s: String) -> Result<Self, Error> {
        if s.strip_prefix("zph1_").is_some_and(|v| {
            v.len() == 52
                && v.bytes().all(|b| ALPHABET.contains(&b))
                && matches!(v.as_bytes()[51], b'A' | b'Q')
        }) {
            Ok(Self(s))
        } else {
            Err(Error::Unauthorized)
        }
    }
}
impl Token {
    pub fn generate() -> Result<Self, Error> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| Error::Unavailable)?;
        let mut out = String::with_capacity(57);
        out.push_str("zph1_");
        let (mut acc, mut bits) = (0u16, 0);
        for b in bytes {
            acc = (acc << 8) | u16::from(b);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                out.push(ALPHABET[usize::from((acc >> bits) & 31)] as char);
            }
        }
        out.push(ALPHABET[usize::from((acc << (5 - bits)) & 31)] as char);
        Ok(Self(out))
    }
    pub fn digest(&self) -> TokenHash {
        TokenHash(Sha256::digest(self.0.as_bytes()).into())
    }
    pub(crate) fn bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct TokenHash(pub [u8; 32]);
impl TokenHash {
    pub fn matches(&self, other: &Self) -> bool {
        self.0.ct_eq(&other.0).into()
    }
}
