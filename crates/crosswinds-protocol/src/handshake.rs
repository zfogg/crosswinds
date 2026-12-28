use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

pub const PROTOCOL_VERSION: u32 = 37;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Compatibility {
    pub version: u32,
    pub gameplay_hash: [u8; 32],
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Incompatible {
    ProtocolVersion,
    GameplayContent,
}

impl Compatibility {
    pub fn current() -> Self {
        static GAMEPLAY_HASH: LazyLock<[u8; 32]> = LazyLock::new(|| {
            content_hash(&[
                include_str!("../../../assets/maps/gale_reach.ron"),
                include_str!("../../../assets/maps/the_bellring.ron"),
                include_str!("../../../assets/maps/bellring_push_event.ron"),
                include_str!("../../../assets/heroes/roster.ron"),
                include_str!("../../../assets/items.ron"),
            ])
        });
        Self {
            version: PROTOCOL_VERSION,
            gameplay_hash: *GAMEPLAY_HASH,
        }
    }

    pub fn validate(self) -> Result<(), Incompatible> {
        let expected = Self::current();
        if self.version != expected.version {
            return Err(Incompatible::ProtocolVersion);
        }
        if self.gameplay_hash != expected.gameplay_hash {
            return Err(Incompatible::GameplayContent);
        }
        Ok(())
    }
}

fn content_hash(files: &[&str]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    for file in files {
        // Git checkouts can use different line endings on different platforms.
        let file = file.replace("\r\n", "\n");
        hasher.update(&(file.len() as u64).to_le_bytes());
        hasher.update(file.as_bytes());
    }
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_hash_is_independent_of_checkout_line_endings() {
        assert_eq!(content_hash(&["a\r\nb\r\n"]), content_hash(&["a\nb\n"]));
        assert_ne!(content_hash(&["ab", "c"]), content_hash(&["a", "bc"]));
    }

    #[test]
    fn compatibility_rejects_version_and_content_mismatches() {
        let mut client = Compatibility::current();
        assert_eq!(client.version, 37);
        assert_eq!(client.validate(), Ok(()));
        client.version = PROTOCOL_VERSION - 1;
        assert_eq!(client.validate(), Err(Incompatible::ProtocolVersion));
        client.version = PROTOCOL_VERSION + 1;
        assert_eq!(client.validate(), Err(Incompatible::ProtocolVersion));
        client.version = PROTOCOL_VERSION;
        client.gameplay_hash[0] ^= 1;
        assert_eq!(client.validate(), Err(Incompatible::GameplayContent));
    }
}
