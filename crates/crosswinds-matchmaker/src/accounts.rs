//! Durable Campaign profiles and opaque matchmaker sessions.

use crate::db::accounts as q;
use crosswinds_protocol::{RoomProfile, RoomProfiles, accounts::PlayerProfile};
use sqlx::{PgPool, Postgres, Transaction};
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

    fn from_row(
        id: Uuid,
        display_name: Option<String>,
        public_tag: Option<i64>,
    ) -> sqlx::Result<Self> {
        let display_name = display_name
            .ok_or_else(|| sqlx::Error::Protocol("Account player missing display_name".into()))?;
        let public_tag = public_tag
            .ok_or_else(|| sqlx::Error::Protocol("Account player missing public_tag".into()))?;
        Ok(Self {
            id,
            display_name,
            public_tag,
        })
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
    q::lock_playfab_sign_in(&mut *tx, playfab_id).await?;
    let existing = q::get_player_by_playfab_id(&mut *tx, Some(playfab_id))
        .await?
        .map(|r| Account::from_row(r.id, r.display_name, r.public_tag))
        .transpose()?;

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
                let r =
                    q::create_account_player(&mut *tx, Uuid::new_v4(), Some(playfab_id)).await?;
                Account::from_row(r.id, r.display_name, r.public_tag)?
            }
        },
    };

    let token = format!("cw_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let digest = blake3::hash(token.as_bytes());
    let expires_at = now + SESSION_SECONDS;
    q::create_account_session(
        &mut *tx,
        digest.as_bytes().as_slice(),
        account.id,
        expires_at,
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
    tx: &mut Transaction<'_, Postgres>,
    identity: &str,
    legacy: Uuid,
    existing: Option<Account>,
) -> sqlx::Result<Option<Account>> {
    let digest = blake3::hash(legacy.as_bytes());
    let legacy_row =
        q::lock_player_by_credential_for_claim(&mut **tx, Some(digest.as_bytes().as_slice()))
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
    q::claim_legacy_player_account(&mut **tx, id, Some(identity))
        .await?
        .map(|r| Account::from_row(r.id, r.display_name, r.public_tag))
        .transpose()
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
    q::authenticate_account_session(pool, digest.as_bytes().as_slice(), now)
        .await?
        .map(|r| Account::from_row(r.id, r.display_name, r.public_tag))
        .transpose()
}

pub async fn revoke(pool: &PgPool, token: &str, now: i64) -> sqlx::Result<bool> {
    let Some(digest) = session_digest(token) else {
        return Ok(false);
    };
    let rows = q::revoke_account_session(pool, digest.as_bytes().as_slice(), now).await?;
    Ok(rows != 0)
}

pub async fn expire_sessions(pool: &PgPool, now: i64) -> sqlx::Result<u64> {
    q::expire_account_sessions(pool, now).await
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
    q::rename_account_player(pool, player, Some(display_name))
        .await?
        .map(|r| Account::from_row(r.id, r.display_name, r.public_tag))
        .transpose()
}

pub async fn room_profiles(pool: &PgPool, reservation: Uuid) -> sqlx::Result<RoomProfiles> {
    let rows = q::list_room_profiles(pool, Some(reservation)).await?;
    let mut profiles = RoomProfiles::default();
    for row in rows {
        let seat = row
            .seat
            .ok_or_else(|| sqlx::Error::Protocol("Managed room profile missing seat".into()))?;
        let display_name = row.display_name.ok_or_else(|| {
            sqlx::Error::Protocol("Managed room profile missing display_name".into())
        })?;
        let tag = row.public_tag.ok_or_else(|| {
            sqlx::Error::Protocol("Managed room profile missing public_tag".into())
        })?;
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
