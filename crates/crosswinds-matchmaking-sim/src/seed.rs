use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

use crosswinds_protocol::{RoomMode, matchmaking::QueueEntry};
use gotel::process::Span as Operation;
use uuid::Uuid;

const SESSION_SECONDS: i64 = 12 * 60 * 60;

const DISPLAY_NAMES: &[&str] = &[
    "Stormwatch",
    "GaleRunner",
    "AnchorKeep",
    "Bellringer",
    "Tidebreaker",
    "LowDocks",
    "HighRoad",
    "KestrelWing",
    "SableBolt",
    "BrannShield",
    "IoneSpark",
    "PipScout",
    "SquallLine",
    "HarborBell",
    "ReefWalker",
    "TempestOar",
    "SeaGlass",
    "Driftwood",
    "SaltSpray",
    "Windward",
    "Leeward",
    "CoveGuard",
    "SpireWatch",
    "MooringPin",
    "BridgeKeep",
    "FogHorn",
    "Breakwater",
    "ShoalRunner",
    "JettyScout",
    "CrestFall",
    "CloudPier",
    "RainSlick",
    "GaleForce",
    "Undertow",
    "Riptide",
    "Barometer",
    "CompassRose",
    "KeelHaul",
    "Mainsail",
    "CrowNest",
    "TidePool",
    "BeaconLit",
    "StormPetrel",
    "OspreyDive",
    "TernFlight",
    "SwellRider",
    "Capstan",
    "Bowline",
    "LanternBay",
    "Cliffside",
    "BargeHand",
    "Sounding",
    "Slipway",
    "Deckhand",
    "Quarterdeck",
    "Helmsman",
    "Lookout",
    "Seawall",
    "EddyLine",
    "Crosswind",
];

#[derive(Clone, Debug)]
pub struct SimAccount {
    pub index: usize,
    pub player_id: Uuid,
    pub display_name: String,
    pub bearer_token: String,
    pub primary_role: Option<u8>,
    pub secondary_role: Option<u8>,
    pub ping_ms: u16,
    pub max_ping_ms: u16,
}

impl SimAccount {
    pub fn queue_entry(&self, region: &str, mode: RoomMode, party: Option<String>) -> QueueEntry {
        QueueEntry {
            mode,
            primary: self.primary_role,
            secondary: self.secondary_role,
            max_ping_ms: self.max_ping_ms,
            region_ping_ms: BTreeMap::from([(region.to_owned(), self.ping_ms)]),
            party,
        }
    }
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn display_name_for(index: usize) -> String {
    let base = DISPLAY_NAMES[index % DISPLAY_NAMES.len()];
    let cycle = index / DISPLAY_NAMES.len();
    if cycle == 0 {
        base.to_owned()
    } else {
        format!("{base}{}", cycle + 1)
    }
}

fn deterministic_player_id(index: usize) -> Uuid {
    // Version 4 UUID layout with deterministic low bits so repeated runs target the same accounts.
    let raw = 0x51a0_0000_0000_4000_8000_0000_0000_0001u128 + index as u128;
    Uuid::from_u128(raw)
}

fn role_preferences(index: usize) -> (Option<u8>, Option<u8>) {
    // Keep ~15% Flex players and evenly balance primary/secondary across roles 1..=5.
    if index % 7 == 6 {
        return (None, None);
    }
    let primary = (index % 5) as u8 + 1;
    let secondary = ((index + 1 + (index / 5) % 4) % 5) as u8 + 1;
    let secondary = if secondary == primary {
        (primary % 5) + 1
    } else {
        secondary
    };
    (Some(primary), Some(secondary))
}

fn initial_rating(index: usize, total: usize) -> (f64, f64) {
    // Spread ratings within a 9-point span around 25.0 so initial skill windows match immediately
    // while still exercising skill-aware team balancing and quality telemetry.
    let frac = if total <= 1 {
        0.5
    } else {
        index as f64 / (total - 1) as f64
    };
    let rating = 20.5 + 9.0 * frac;
    (rating, 6.5)
}

fn simulated_ping(index: usize) -> (u16, u16) {
    let ping = 18 + ((index * 7) % 31) as u16;
    let max_ping = 100 + ((index * 11) % 51) as u16;
    (ping, max_ping)
}

fn fresh_session_token() -> String {
    format!("cw_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

pub fn legacy_accounts(count: usize) -> Vec<SimAccount> {
    (0..count)
        .map(|index| {
            let player_id = deterministic_player_id(index);
            let (primary_role, secondary_role) = role_preferences(index);
            let (ping_ms, max_ping_ms) = simulated_ping(index);
            SimAccount {
                index,
                player_id,
                display_name: display_name_for(index),
                bearer_token: player_id.to_string(),
                primary_role,
                secondary_role,
                ping_ms,
                max_ping_ms,
            }
        })
        .collect()
}

pub async fn seed_database_accounts(
    database_url: &str,
    count: usize,
) -> Result<Vec<SimAccount>, Box<dyn std::error::Error + Send + Sync>> {
    let span = Operation::start("sim.seed_accounts");
    span.attribute("sim.players", count as i64);

    let (mut client, connection) =
        tokio_postgres::connect(database_url, tokio_postgres::NoTls).await?;
    let driver = tokio::spawn(async move {
        if let Err(error) = connection.await {
            bevy_log::warn!("PostgreSQL seed connection ended: {error}");
        }
    });

    let tx = client.transaction().await?;
    let expires_at = now_secs() + SESSION_SECONDS;
    let mut accounts = Vec::with_capacity(count);
    let mut created = 0i64;

    for index in 0..count {
        let playfab_id = format!("SIMBOT{:04}", index + 1);
        let candidate_id = deterministic_player_id(index);
        let display_name = display_name_for(index);
        let (rating, uncertainty) = initial_rating(index, count);

        let inserted = tx
            .execute(
                "INSERT INTO players (id, playfab_id, display_name, public_tag, rating, uncertainty)
                 VALUES ($1, $2, $3, nextval('player_public_tags'), $4, $5)
                 ON CONFLICT (playfab_id) DO NOTHING",
                &[&candidate_id, &playfab_id, &display_name, &rating, &uncertainty],
            )
            .await?;
        created += inserted as i64;

        let row = tx
            .query_one(
                "SELECT id, display_name FROM players WHERE playfab_id = $1",
                &[&playfab_id],
            )
            .await?;
        let player_id: Uuid = row.get(0);
        let stored_name: String = row.get(1);

        let token = fresh_session_token();
        let digest = blake3::hash(token.as_bytes());
        let digest_bytes = digest.as_bytes().as_slice();
        tx.execute(
            "INSERT INTO account_sessions (token_digest, player_id, expires_at)
             VALUES ($1, $2, $3)",
            &[&digest_bytes, &player_id, &expires_at],
        )
        .await?;

        let (primary_role, secondary_role) = role_preferences(index);
        let (ping_ms, max_ping_ms) = simulated_ping(index);
        accounts.push(SimAccount {
            index,
            player_id,
            display_name: stored_name,
            bearer_token: token,
            primary_role,
            secondary_role,
            ping_ms,
            max_ping_ms,
        });
    }

    tx.commit().await?;
    drop(client);
    let _ = driver.await;

    span.attribute("sim.players_created", created);
    span.finish("seeded", None);
    bevy_log::info!(
        name: "sim.accounts_seeded",
        { sim.players = count as i64, sim.players_created = created },
        "Simulated matchmaking accounts seeded"
    );
    Ok(accounts)
}

pub async fn extend_sessions(
    database_url: &str,
    accounts: &[SimAccount],
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let span = Operation::start("sim.refresh_sessions");
    let (mut client, connection) =
        tokio_postgres::connect(database_url, tokio_postgres::NoTls).await?;
    let driver = tokio::spawn(async move {
        if let Err(error) = connection.await {
            bevy_log::warn!("PostgreSQL session refresh connection ended: {error}");
        }
    });

    let tx = client.transaction().await?;
    let expires_at = now_secs() + SESSION_SECONDS;
    for account in accounts {
        let digest = blake3::hash(account.bearer_token.as_bytes());
        let digest_bytes = digest.as_bytes().as_slice();
        tx.execute(
            "INSERT INTO account_sessions (token_digest, player_id, expires_at)
             VALUES ($1, $2, $3)
             ON CONFLICT (token_digest) DO UPDATE SET expires_at = EXCLUDED.expires_at",
            &[&digest_bytes, &account.player_id, &expires_at],
        )
        .await?;
    }

    tx.commit().await?;
    drop(client);
    let _ = driver.await;
    span.finish("refreshed", None);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_are_valid_and_unique_for_dozens_of_players() {
        let accounts = legacy_accounts(60);
        let mut names = std::collections::HashSet::new();
        for account in &accounts {
            assert!(!account.display_name.is_empty());
            assert!(account.display_name.chars().count() <= 24);
            assert!(!account.display_name.contains('#'));
            assert!(names.insert(account.display_name.clone()));
            assert_eq!(account.player_id.get_version_num(), 4);
            assert!(account.ping_ms <= account.max_ping_ms);
        }
    }

    #[test]
    fn role_preferences_cover_all_five_roles_without_duplicate_secondary() {
        let accounts = legacy_accounts(48);
        let mut primaries = [0usize; 5];
        for account in &accounts {
            if let Some(p) = account.primary_role {
                assert!((1..=5).contains(&p));
                assert_ne!(account.primary_role, account.secondary_role);
                primaries[usize::from(p - 1)] += 1;
            }
        }
        assert!(primaries.iter().all(|&count| count >= 6));
    }
}
