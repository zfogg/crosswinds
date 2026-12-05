use crosswinds_protocol::{NETCODE_PROTOCOL_ID, PlayerId};
use lightyear::netcode::{CONNECT_TOKEN_BYTES, ConnectToken, Key};
use std::{io, net::SocketAddr};
use subtle::ConstantTimeEq;

const RECONNECT_BIT: u64 = 1 << 63;
const INVITE_LIFETIME: i32 = 600;
const RECONNECT_TICKET_LIFETIME: i32 = 6 * 60 * 60;

pub(crate) fn identify(peer_id: u64) -> Option<(PlayerId, bool)> {
    let player = u8::try_from(peer_id & !RECONNECT_BIT)
        .ok()?
        .checked_sub(1)?;
    (usize::from(player) < crate::lobby::SEAT_COUNT)
        .then_some((PlayerId(player), peer_id & RECONNECT_BIT != 0))
}

pub(crate) fn ticket(
    address: SocketAddr,
    key: Key,
    player: PlayerId,
    reconnect: bool,
) -> io::Result<[u8; CONNECT_TOKEN_BYTES]> {
    let seat = u64::from(player.0) + 1;
    let peer_id = if reconnect {
        seat | RECONNECT_BIT
    } else {
        seat
    };
    let expiry = if reconnect {
        RECONNECT_TICKET_LIFETIME
    } else {
        INVITE_LIFETIME
    };
    ConnectToken::build(address, NETCODE_PROTOCOL_ID, peer_id, key)
        .expire_seconds(expiry)
        .timeout_seconds(3)
        .generate()
        .map_err(|error| io::Error::other(error.to_string()))?
        .try_into_bytes()
}

#[derive(Default)]
pub(crate) struct Reconnect {
    confirmed: Option<Key>,
    pending: Option<Key>,
}

impl Reconnect {
    pub fn accepts(&self, reconnect: bool, supplied: Option<Key>) -> bool {
        match (reconnect, supplied) {
            (false, None) => self.confirmed.is_none(),
            (true, Some(supplied)) => {
                self.confirmed
                    .is_some_and(|proof| proof.ct_eq(&supplied).into())
                    || self
                        .pending
                        .is_some_and(|proof| proof.ct_eq(&supplied).into())
            }
            _ => false,
        }
    }

    pub fn offer(&mut self, supplied: Option<Key>, next: Key) -> Key {
        if let Some(proof) = supplied {
            // Rejoining with the pending proof also proves that Welcome arrived.
            self.confirm(proof);
        }
        *self.pending.get_or_insert(next)
    }

    pub fn confirm(&mut self, proof: Key) {
        if self
            .pending
            .is_some_and(|pending| pending.ct_eq(&proof).into())
        {
            self.confirmed = self.pending.take();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_uses_distinct_peer_domain_and_rotating_secret() {
        assert_eq!(identify(1), Some((PlayerId(0), false)));
        assert_eq!(identify(RECONNECT_BIT | 1), Some((PlayerId(0), true)));
        assert_eq!(identify(RECONNECT_BIT | 11), None);
        assert_eq!(identify(0), None);
        let mut grant = Reconnect::default();
        assert!(grant.accepts(false, None));
        assert!(!grant.accepts(true, Some([1; 32])));
        assert_eq!(grant.offer(None, [1; 32]), [1; 32]);
        assert!(grant.accepts(false, None));
        grant.confirm([1; 32]);
        assert!(!grant.accepts(false, None));
        assert!(grant.accepts(true, Some([1; 32])));
        assert_eq!(grant.offer(Some([1; 32]), [2; 32]), [2; 32]);
        assert!(grant.accepts(true, Some([1; 32])));
        grant.confirm([2; 32]);
        assert!(!grant.accepts(true, Some([1; 32])));
        assert!(grant.accepts(true, Some([2; 32])));
    }
}
