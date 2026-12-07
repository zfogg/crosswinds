//! Durable Campaign profiles and opaque matchmaker sessions.

use crosswinds_protocol::{RoomProfile, RoomProfiles, accounts::PlayerProfile};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

const SESSION_SECONDS: i64 = 12 * 60 * 60;

#[derive(sqlx::FromRow)]
pub struct Account {
    pub id: Uuid,
    display_name: String,
    public_tag: i64,
}

impl Account {
    pub fn profile(self) -> PlayerProfile {
        PlayerProfile::new(self.id.to_string(), self.display_name, self.public_tag)
    }
}

pub struct IssuedSession {
    pub token: String,
    pub expires_at: i64,
    pub account: Account,
}

/// A missing result means the installation claim conflicted or did not exist.
pub async fn issue_session(
    pool: &PgPool,
    playfab_id: &str,
    legacy: Option<Uuid>,
    now: i64,
) -> sqlx::Result<Option<IssuedSession>> {
    let mut tx = pool.begin().await?;
    // Serialize first sign-ins for this identity. A legacy claim also locks its player row.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 43524401760413))")
        .bind(playfab_id)
        .execute(&mut *tx)
        .await?;
    let existing: Option<Account> =
        sqlx::query_as("SELECT id, display_name, public_tag FROM players WHERE playfab_id = $1")
            .bind(playfab_id)
            .fetch_optional(&mut *tx)
            .await?;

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
                sqlx::query_as(
                    "WITH tag AS (SELECT nextval('player_public_tags') AS public_tag)
                 INSERT INTO players (id, playfab_id, display_name, public_tag)
                 SELECT $1, $2, 'Player' || public_tag, public_tag FROM tag
                 RETURNING id, display_name, public_tag",
                )
                .bind(Uuid::new_v4())
                .bind(playfab_id)
                .fetch_one(&mut *tx)
                .await?
            }
        },
    };

    let token = format!("cw_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let digest = blake3::hash(token.as_bytes());
    let expires_at = now + SESSION_SECONDS;
    sqlx::query(
        "INSERT INTO account_sessions (token_digest, player_id, expires_at) VALUES ($1, $2, $3)",
    )
    .bind(digest.as_bytes().as_slice())
    .bind(account.id)
    .bind(expires_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(IssuedSession {
        token,
        expires_at,
        account,
    }))
}

async fn claim(
    tx: &mut Transaction<'_, Postgres>,
    identity: &str,
    legacy: Uuid,
    existing: Option<Account>,
) -> sqlx::Result<Option<Account>> {
    let digest = blake3::hash(legacy.as_bytes());
    let legacy_row: Option<(Uuid, Option<String>)> =
        sqlx::query_as("SELECT id, playfab_id FROM players WHERE credential = $1 FOR UPDATE")
            .bind(digest.as_bytes().as_slice())
            .fetch_optional(&mut **tx)
            .await?;
    let Some((id, owner)) = legacy_row else {
        return Ok(None);
    };
    if let Some(existing) = existing {
        return Ok((existing.id == id).then_some(existing));
    }
    if owner.is_some() {
        return Ok(None);
    }
    sqlx::query_as(
        "WITH tag AS (SELECT nextval('player_public_tags') AS public_tag)
         UPDATE players SET playfab_id = $2, display_name = 'Player' || tag.public_tag,
           public_tag = tag.public_tag
         FROM tag WHERE id = $1 RETURNING id, display_name, players.public_tag",
    )
    .bind(id)
    .bind(identity)
    .fetch_optional(&mut **tx)
    .await
}

fn session_digest(token: &str) -> Option<blake3::Hash> {
    let encoded = token.strip_prefix("cw_")?;
    (encoded.len() == 64 && encoded.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| blake3::hash(token.as_bytes()))
}

pub async fn authenticate(pool: &PgPool, token: &str, now: i64) -> sqlx::Result<Option<Account>> {
    let Some(digest) = session_digest(token) else {
        return Ok(None);
    };
    sqlx::query_as(
        "SELECT p.id, p.display_name, p.public_tag FROM account_sessions s
         JOIN players p ON p.id = s.player_id WHERE s.token_digest = $1 AND s.expires_at > $2",
    )
    .bind(digest.as_bytes().as_slice())
    .bind(now)
    .fetch_optional(pool)
    .await
}

pub async fn revoke(pool: &PgPool, token: &str, now: i64) -> sqlx::Result<bool> {
    let Some(digest) = session_digest(token) else {
        return Ok(false);
    };
    let result =
        sqlx::query("DELETE FROM account_sessions WHERE token_digest = $1 AND expires_at > $2")
            .bind(digest.as_bytes().as_slice())
            .bind(now)
            .execute(pool)
            .await?;
    Ok(result.rows_affected() != 0)
}

pub async fn expire_sessions(pool: &PgPool, now: i64) -> sqlx::Result<u64> {
    let result = sqlx::query("DELETE FROM account_sessions WHERE expires_at <= $1")
        .bind(now)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

pub fn valid_display_name(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    (!trimmed.is_empty()
        && trimmed.chars().count() <= 24
        && !value.contains('#')
        && !value.chars().any(char::is_control))
    .then_some(trimmed)
}

pub async fn rename(
    pool: &PgPool,
    player: Uuid,
    display_name: &str,
) -> sqlx::Result<Option<Account>> {
    let Some(display_name) = valid_display_name(display_name) else {
        return Ok(None);
    };
    sqlx::query_as(
        "UPDATE players SET display_name = $2 WHERE id = $1 AND playfab_id IS NOT NULL
         RETURNING id, display_name, public_tag",
    )
    .bind(player)
    .bind(display_name)
    .fetch_optional(pool)
    .await
}

pub async fn room_profiles(pool: &PgPool, reservation: Uuid) -> sqlx::Result<RoomProfiles> {
    let rows: Vec<(i16, String, i64)> = sqlx::query_as(
        "SELECT q.seat, p.display_name, p.public_tag FROM queue_players q
         JOIN players p ON p.id = q.player_id WHERE q.reservation_id = $1
           AND q.seat IS NOT NULL AND p.playfab_id IS NOT NULL",
    )
    .bind(reservation)
    .fetch_all(pool)
    .await?;
    let mut profiles = RoomProfiles::default();
    for (seat, display_name, tag) in rows {
        let slot = profiles.get_mut(seat as usize).ok_or_else(|| {
            sqlx::Error::Protocol("Managed room profile has an invalid seat".into())
        })?;
        *slot = Some(RoomProfile {
            display_name,
            public_tag: format!("{tag:06}"),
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
