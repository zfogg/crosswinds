//! Durable Campaign profiles and opaque matchmaker sessions.

use crate::db_exec::{self, DbPool, DbResult, DbTx, get_client, traced, traced_opt};
use crosswinds_db::queries::accounts as q;
use crosswinds_protocol::{RoomProfile, RoomProfiles, accounts::PlayerProfile};
use uuid::Uuid;

const SESSION_SECONDS: i64 = 12 * 60 * 60;

pub struct Account {
    pub id: Uuid,
    display_name: String,
    public_tag: i64,
}

impl Account {
    pub fn profile(self) -> PlayerProfile {
        PlayerProfile::new(self.id.to_string(), self.display_name, self.public_tag)
    }

    fn from_row(id: Uuid, display_name: String, public_tag: i64) -> Self {
        Self {
            id,
            display_name,
            public_tag,
        }
    }
}

pub struct IssuedSession {
    pub token: String,
    pub expires_at: i64,
    pub account: Account,
}

/// A missing result means the installation claim conflicted or did not exist.
pub async fn issue_session(
    pool: &DbPool,
    playfab_id: &str,
    legacy: Option<Uuid>,
    now: i64,
) -> DbResult<Option<IssuedSession>> {
    let mut client = get_client(pool).await?;
    let mut tx = client.transaction().await?;
    // Serialize first sign-ins for this identity. A legacy claim also locks its player row.
    traced(
        "lock_playfab_sign_in",
        "SELECT pg_advisory_xact_lock(hashtextextended($1::text, 43524401760413))",
        1,
        || async {
            let stmt = q::lock_playfab_sign_in();
            stmt.bind(&tx, &playfab_id).one().await
        },
    )
    .await?;
    let existing = traced_opt(
        "get_player_by_playfab_id",
        "SELECT id, display_name, public_tag FROM players WHERE playfab_id = $1",
        1,
        || async {
            let stmt = q::get_player_by_playfab_id();
            stmt.bind(&tx, &Some(playfab_id)).opt().await
        },
    )
    .await?
    .map(|r| Account::from_row(r.id, r.display_name, r.public_tag));

    let account = match legacy {
        Some(legacy) => {
            let Some(account) = claim(&mut tx, playfab_id, legacy, existing).await? else {
                return Ok(None);
            };
            account
        }
        None => match existing {
            Some(account) => account,
            None => {
                let new_id = Uuid::new_v4();
                let r = traced(
                    "create_account_player",
                    "INSERT INTO players (id, playfab_id, display_name, public_tag) VALUES ($1, $2, ...) RETURNING id, display_name, public_tag",
                    2,
                    || async {
                        let stmt = q::create_account_player();
                        stmt.bind(&tx, &new_id, &Some(playfab_id)).one().await
                    },
                )
                .await?;
                Account::from_row(r.id, r.display_name, r.public_tag)
            }
        },
    };

    let token = format!("cw_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let digest = blake3::hash(token.as_bytes());
    let expires_at = now + SESSION_SECONDS;
    let digest_slice = digest.as_bytes().as_slice();
    traced(
        "create_account_session",
        "INSERT INTO account_sessions (token_digest, player_id, expires_at) VALUES ($1, $2, $3)",
        3,
        || async {
            let stmt = q::create_account_session();
            stmt.bind(&tx, &digest_slice, &account.id, &expires_at)
                .await
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Some(IssuedSession {
        token,
        expires_at,
        account,
    }))
}

async fn claim(
    tx: &mut DbTx<'_>,
    identity: &str,
    legacy: Uuid,
    existing: Option<Account>,
) -> DbResult<Option<Account>> {
    let digest = blake3::hash(legacy.as_bytes());
    let digest_slice = digest.as_bytes().as_slice();
    let legacy_row = traced_opt(
        "lock_player_by_credential_for_claim",
        "SELECT id, playfab_id FROM players WHERE credential = $1 FOR UPDATE",
        1,
        || async {
            let stmt = q::lock_player_by_credential_for_claim();
            stmt.bind(&**tx, &Some(digest_slice)).opt().await
        },
    )
    .await?;
    let Some(legacy_row) = legacy_row else {
        return Ok(None);
    };
    let (id, owner) = (legacy_row.id, legacy_row.playfab_id);
    if let Some(existing) = existing {
        return Ok((existing.id == id).then_some(existing));
    }
    if owner.is_some() {
        return Ok(None);
    }
    Ok(traced_opt(
        "claim_legacy_player_account",
        "UPDATE players SET playfab_id = $1, display_name = ..., public_tag = ... WHERE id = $2 RETURNING id, display_name, public_tag",
        2,
        || async {
            let stmt = q::claim_legacy_player_account();
            stmt.bind(&**tx, &Some(identity), &id).opt().await
        },
    )
    .await?
    .map(|r| Account::from_row(r.id, r.display_name, r.public_tag)))
}

fn session_digest(token: &str) -> Option<blake3::Hash> {
    let encoded = token.strip_prefix("cw_")?;
    (encoded.len() == 64 && encoded.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| blake3::hash(token.as_bytes()))
}

pub async fn authenticate(pool: &DbPool, token: &str, now: i64) -> DbResult<Option<Account>> {
    let Some(digest) = session_digest(token) else {
        return Ok(None);
    };
    let client = get_client(pool).await?;
    let digest_slice = digest.as_bytes().as_slice();
    Ok(traced_opt(
        "authenticate_account_session",
        "SELECT p.id, p.display_name, p.public_tag FROM account_sessions s JOIN players p ON p.id = s.player_id WHERE s.token_digest = $1 AND s.expires_at > $2",
        2,
        || async {
            let stmt = q::authenticate_account_session();
            stmt.bind(&client, &digest_slice, &now).opt().await
        },
    )
    .await?
    .map(|r| Account::from_row(r.id, r.display_name, r.public_tag)))
}

pub async fn revoke(pool: &DbPool, token: &str, now: i64) -> DbResult<bool> {
    let Some(digest) = session_digest(token) else {
        return Ok(false);
    };
    let client = get_client(pool).await?;
    let digest_slice = digest.as_bytes().as_slice();
    let rows = traced(
        "revoke_account_session",
        "DELETE FROM account_sessions WHERE token_digest = $1 AND expires_at > $2",
        2,
        || async {
            let stmt = q::revoke_account_session();
            stmt.bind(&client, &digest_slice, &now).await
        },
    )
    .await?;
    Ok(rows != 0)
}

pub async fn expire_sessions(pool: &DbPool, now: i64) -> DbResult<u64> {
    let client = get_client(pool).await?;
    Ok(traced(
        "expire_account_sessions",
        "DELETE FROM account_sessions WHERE expires_at <= $1",
        1,
        || async {
            let stmt = q::expire_account_sessions();
            stmt.bind(&client, &now).await
        },
    )
    .await?)
}

pub fn valid_display_name(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    (!trimmed.is_empty()
        && trimmed.chars().count() <= 24
        && !value.contains('#')
        && !value.chars().any(char::is_control))
    .then_some(trimmed)
}

pub async fn rename(pool: &DbPool, player: Uuid, display_name: &str) -> DbResult<Option<Account>> {
    let Some(display_name) = valid_display_name(display_name) else {
        return Ok(None);
    };
    let client = get_client(pool).await?;
    Ok(traced_opt(
        "rename_account_player",
        "UPDATE players SET display_name = $1 WHERE id = $2 AND playfab_id IS NOT NULL RETURNING id, display_name, public_tag",
        2,
        || async {
            let stmt = q::rename_account_player();
            stmt.bind(&client, &Some(display_name), &player).opt().await
        },
    )
    .await?
    .map(|r| Account::from_row(r.id, r.display_name, r.public_tag)))
}

pub async fn room_profiles(pool: &DbPool, reservation: Uuid) -> DbResult<RoomProfiles> {
    let client = get_client(pool).await?;
    let rows = traced(
        "list_room_profiles",
        "SELECT q.seat, p.display_name, p.public_tag FROM queue_players q JOIN players p ON p.id = q.player_id WHERE q.reservation_id = $1 AND q.seat IS NOT NULL AND p.playfab_id IS NOT NULL",
        1,
        || async {
            let stmt = q::list_room_profiles();
            stmt.bind(&client, &Some(reservation)).all().await
        },
    )
    .await?;
    let mut profiles = RoomProfiles::default();
    for row in rows {
        let slot = profiles
            .get_mut(row.seat as usize)
            .ok_or_else(|| db_exec::DbError::Pool(deadpool_postgres::PoolError::Closed))?;
        *slot = Some(RoomProfile {
            display_name: row.display_name,
            public_tag: format!("{:06}", row.public_tag),
        });
    }
    Ok(profiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_allow_unicode_and_spaces_and_reserve_the_handle_separator() {
        assert_eq!(valid_display_name("  漣 Stormcrow  "), Some("漣 Stormcrow"));
        assert_eq!(
            valid_display_name(&"é".repeat(24)).unwrap().chars().count(),
            24
        );
        for invalid in ["", "    ", "a#b", "a\n", "a\0b", &"é".repeat(25)] {
            assert_eq!(valid_display_name(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn session_tokens_have_a_distinct_shape_from_installation_credentials() {
        assert!(session_digest(&Uuid::new_v4().to_string()).is_none());
        assert!(session_digest(&format!("cw_{}", "z".repeat(64))).is_none());
        assert!(session_digest(&format!("cw_{}", "a".repeat(63))).is_none());
        assert!(session_digest(&format!("cw_{}", "a".repeat(64))).is_some());
    }
}
