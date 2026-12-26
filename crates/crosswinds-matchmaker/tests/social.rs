use std::collections::BTreeMap;

use crosswinds_matchmaker::{accounts, social, storage};
use crosswinds_protocol::{matchmaking::QueueEntry, social::SocialAction as A};

#[path = "support/postgres.rs"]
mod test_database;

#[tokio::test]
async fn postgres_friend_capacity_is_atomic_and_presence_is_private() {
    use crosswinds_protocol::social::FRIEND_LIMIT;
    test_database::run(|pool| async move {
        let center = accounts::issue_session(&pool, "center", None, storage::now())
            .await?
            .unwrap()
            .account;
        let id = center.id;
        let center = center.profile();
        sqlx::query(
            "WITH seed AS (
               INSERT INTO players (id,playfab_id,display_name,public_tag)
               SELECT gen_random_uuid(),'seed-'||i,'Sprite '||i,nextval('player_public_tags')
               FROM generate_series(1,$2) AS i RETURNING id
             )
             INSERT INTO friendships (low_player,high_player,requester,accepted)
             SELECT least($1,id),greatest($1,id),$1,true FROM seed",
        )
        .bind(id)
        .bind((FRIEND_LIMIT - 1) as i32)
        .execute(&pool)
        .await?;
        let first = accounts::issue_session(&pool, "first", None, storage::now())
            .await?
            .unwrap()
            .account;
        let second = accounts::issue_session(&pool, "second", None, storage::now())
            .await?
            .unwrap()
            .account;
        let first_id = first.id;
        let second_id = second.id;
        let first = first.profile().public_tag;
        let second = second.profile().public_tag;
        for sender in [first_id, second_id] {
            social::apply(
                &pool,
                sender,
                A::RequestFriend {
                    handle: center.handle.clone(),
                },
                None,
            )
            .await
            .unwrap();
            social::observe_presence(&pool, sender).await?;
        }
        assert!(social::view(&pool, id).await?.online_friends.is_empty());
        let (a, b) = tokio::join!(
            social::apply(&pool, id, A::AcceptFriend { tag: first.clone() }, None),
            social::apply(
                &pool,
                id,
                A::AcceptFriend {
                    tag: second.clone()
                },
                None
            ),
        );
        let (winner, winner_id) = match (a, b) {
            (Ok(()), Err(social::Error::FriendLimit)) => (first, first_id),
            (Err(social::Error::FriendLimit), Ok(())) => (second, second_id),
            _ => panic!("exactly one request can fill the last slot"),
        };
        let state = social::view(&pool, id).await?;
        assert_eq!(state.friends.len(), FRIEND_LIMIT);
        assert_eq!(state.online_friends, [winner]);
        sqlx::query("UPDATE players SET social_seen_at=$2 WHERE id=$1")
            .bind(winner_id)
            .bind(storage::now() - 46)
            .execute(&pool)
            .await?;
        assert!(social::view(&pool, id).await?.online_friends.is_empty());
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_player_reports_and_mutes_are_private_idempotent_and_channel_specific() {
    use crosswinds_protocol::social::{MuteChannel, ReportReason};
    test_database::run(|pool| async move {
        let actor = accounts::issue_session(&pool, "reporter", None, storage::now())
            .await?
            .unwrap()
            .account;
        let other = accounts::issue_session(&pool, "other", None, storage::now())
            .await?
            .unwrap()
            .account;
        let other_id = other.id;
        let tag = other.profile().public_tag;
        for channel in [MuteChannel::Voice, MuteChannel::Text] {
            social::apply(
                &pool,
                actor.id,
                A::Mute {
                    tag: tag.clone(),
                    channel,
                    muted: true,
                },
                None,
            )
            .await
            .unwrap();
        }
        let state = social::view(&pool, actor.id).await?;
        assert_eq!(state.mutes.len(), 1);
        assert!(state.mutes[0].voice && state.mutes[0].text);
        assert!(social::view(&pool, other_id).await?.mutes.is_empty());
        social::apply(
            &pool,
            actor.id,
            A::Mute {
                tag: tag.clone(),
                channel: MuteChannel::Voice,
                muted: false,
            },
            None,
        )
        .await
        .unwrap();
        let state = social::view(&pool, actor.id).await?;
        assert!(!state.mutes[0].voice && state.mutes[0].text);
        for _ in 0..2 {
            social::apply(
                &pool,
                actor.id,
                A::Report {
                    tag: tag.clone(),
                    reason: ReportReason::Cheating,
                },
                None,
            )
            .await
            .unwrap();
        }
        let reports: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM player_reports WHERE player_id=$1 AND target_id=$2",
        )
        .bind(actor.id)
        .bind(other_id)
        .fetch_one(&pool)
        .await?;
        assert_eq!(reports, 1);
        assert!(matches!(
            social::apply(
                &pool,
                actor.id,
                A::Report {
                    tag: actor.profile().public_tag,
                    reason: ReportReason::Other,
                },
                None
            )
            .await,
            Err(social::Error::Conflict)
        ));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_party_requires_mutual_friends_and_launches_the_ready_roster_once() {
    test_database::run(|pool| async move {
        let alice = accounts::issue_session(&pool, "alice", None, storage::now())
            .await?
            .unwrap()
            .account;
        let bob = accounts::issue_session(&pool, "bob", None, storage::now())
            .await?
            .unwrap()
            .account;
        let alice_id = alice.id;
        let bob_id = bob.id;
        let alice_tag = alice.profile().public_tag;
        let bob_profile = bob.profile();
        let bob_tag = bob_profile.public_tag;
        social::apply(&pool, alice_id, A::CreateParty, None)
            .await
            .unwrap();
        assert!(matches!(
            social::apply(
                &pool,
                alice_id,
                A::Invite {
                    tag: bob_tag.clone()
                },
                None
            )
            .await,
            Err(social::Error::Conflict)
        ));

        social::apply(
            &pool,
            alice_id,
            A::RequestFriend {
                handle: bob_profile.handle,
            },
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            social::view(&pool, bob_id).await?.incoming_requests[0].tag,
            alice_tag
        );
        social::apply(
            &pool,
            bob_id,
            A::AcceptFriend {
                tag: alice_tag.clone(),
            },
            None,
        )
        .await
        .unwrap();
        assert_eq!(social::view(&pool, alice_id).await?.friends[0].tag, bob_tag);
        social::apply(
            &pool,
            alice_id,
            A::Invite {
                tag: bob_tag.clone(),
            },
            None,
        )
        .await
        .unwrap();
        social::apply(&pool, bob_id, A::AcceptInvite { tag: alice_tag }, None)
            .await
            .unwrap();
        let occasions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM party_occasions WHERE low_player=least($1::uuid,$2::uuid) AND high_player=greatest($1::uuid,$2::uuid)",
        ).bind(alice_id).bind(bob_id).fetch_one(&pool).await?;
        assert_eq!(occasions, 1);

        social::apply(&pool, alice_id, A::StartCheck, None)
            .await
            .unwrap();
        let stale = social::view(&pool, alice_id)
            .await?
            .party
            .unwrap()
            .check
            .unwrap();
        let (left, right) = tokio::join!(
            social::apply(&pool, alice_id, A::Claim { role: 4 }, None),
            social::apply(&pool, bob_id, A::Claim { role: 4 }, None),
        );
        assert_ne!(left.is_ok(), right.is_ok());

        let preferences = QueueEntry {
            max_ping_ms: 100,
            region_ping_ms: BTreeMap::from([("local".into(), 25)]),
            ..QueueEntry::default()
        };
        assert!(matches!(
            social::apply(
                &pool,
                alice_id,
                A::Ready {
                    check: stale,
                    preferences: preferences.clone()
                },
                None
            )
            .await,
            Err(social::Error::Conflict)
        ));

        social::apply(&pool, alice_id, A::StartCheck, None)
            .await
            .unwrap();
        let check = social::view(&pool, alice_id)
            .await?
            .party
            .unwrap()
            .check
            .unwrap();
        assert!(matches!(
            social::apply(
                &pool,
                alice_id,
                A::Launch {
                    check: check.clone()
                },
                None
            )
            .await,
            Err(social::Error::Conflict)
        ));
        assert!(storage::waiting(&pool).await?.is_empty());

        for player in [alice_id, bob_id] {
            social::apply(
                &pool,
                player,
                A::Ready {
                    check: check.clone(),
                    preferences: preferences.clone(),
                },
                None,
            )
            .await
            .unwrap();
        }
        for _ in 0..2 {
            social::apply(
                &pool,
                alice_id,
                A::Launch {
                    check: check.clone(),
                },
                None,
            )
            .await
            .unwrap();
        }
        let tickets = storage::waiting(&pool).await?;
        assert_eq!(tickets.len(), 1);
        assert_eq!(tickets[0].players.len(), 2);
        assert_eq!(
            tickets[0]
                .players
                .iter()
                .filter(|p| p.locked_role == Some(4))
                .count(),
            1
        );

        social::apply(&pool, bob_id, A::Claim { role: 0 }, None)
            .await
            .unwrap();
        assert!(storage::waiting(&pool).await?.is_empty());
        assert_eq!(
            social::view(&pool, alice_id)
                .await?
                .party
                .unwrap()
                .members
                .len(),
            2
        );
        social::apply(&pool, alice_id, A::Promote { tag: bob_tag }, None)
            .await
            .unwrap();
        assert!(
            social::view(&pool, bob_id)
                .await?
                .party
                .unwrap()
                .members
                .iter()
                .any(|member| member.role == 0 && member.leader)
        );
        let occupied = social::view(&pool, alice_id)
            .await?
            .party
            .unwrap()
            .members
            .iter()
            .find(|member| !member.leader)
            .unwrap()
            .role;
        social::apply(&pool, bob_id, A::SwapWithBench { role: occupied }, None)
            .await
            .unwrap();
        let rotated = social::view(&pool, bob_id).await?.party.unwrap();
        assert!(
            rotated
                .members
                .iter()
                .any(|member| member.role == occupied && member.leader)
        );

        social::apply(&pool, alice_id, A::Claim { role: 5 }, None)
            .await
            .unwrap();
        sqlx::query("UPDATE social_members SET seen_at=0 WHERE player_id=$1")
            .bind(bob_id)
            .execute(&pool)
            .await?;
        assert!(social::observe_presence(&pool, alice_id).await?);
        assert!(
            social::view(&pool, alice_id)
                .await?
                .party
                .unwrap()
                .members
                .iter()
                .any(|member| member.role == 5 && member.leader)
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_coop_launch_is_unrated_and_chat_is_party_scoped() {
    test_database::run(|pool| async move {
        let alice = accounts::issue_session(&pool, "coop-alice", None, storage::now())
            .await?
            .unwrap()
            .account;
        let bob = accounts::issue_session(&pool, "coop-bob", None, storage::now())
            .await?
            .unwrap()
            .account;
        let alice_id = alice.id;
        let bob_id = bob.id;
        let alice_tag = alice.profile().public_tag;
        let bob_profile = bob.profile();
        social::apply(&pool, alice_id, A::CreateParty, None)
            .await
            .unwrap();
        let party_id = social::view(&pool, alice_id).await?.party.unwrap().id;
        social::apply(
            &pool,
            alice_id,
            A::SendMessage {
                party_id: party_id.clone(),
                body: "Before joining".into(),
            },
            None,
        )
        .await
        .unwrap();
        social::apply(
            &pool,
            alice_id,
            A::RequestFriend {
                handle: bob_profile.handle,
            },
            None,
        )
        .await
        .unwrap();
        social::apply(
            &pool,
            bob_id,
            A::AcceptFriend {
                tag: alice_tag.clone(),
            },
            None,
        )
        .await
        .unwrap();
        social::apply(
            &pool,
            alice_id,
            A::Invite {
                tag: bob_profile.public_tag.clone(),
            },
            None,
        )
        .await
        .unwrap();
        social::apply(
            &pool,
            bob_id,
            A::AcceptInvite {
                tag: alice_tag.clone(),
            },
            None,
        )
        .await
        .unwrap();
        assert!(social::view(&pool, bob_id).await?.messages.is_empty());
        social::apply(
            &pool,
            bob_id,
            A::SendMessage {
                party_id,
                body: "Ready for bots".into(),
            },
            None,
        )
        .await
        .unwrap();
        let messages = social::view(&pool, alice_id).await?.messages;
        assert_eq!(messages.last().unwrap().body, "Ready for bots");
        social::apply(
            &pool,
            alice_id,
            A::ReportMessage {
                id: messages.last().unwrap().id,
            },
            None,
        )
        .await
        .unwrap();
        social::apply(
            &pool,
            alice_id,
            A::SetChatBlock {
                tag: bob_profile.public_tag,
                blocked: true,
            },
            None,
        )
        .await
        .unwrap();
        assert_eq!(social::view(&pool, alice_id).await?.messages.len(), 1);

        social::apply(&pool, alice_id, A::StartCoop, None)
            .await
            .unwrap();
        let party = social::view(&pool, alice_id).await?.party.unwrap();
        assert!(party.coop_check);
        let check = party.check.unwrap();
        for player in [alice_id, bob_id] {
            let preferences = QueueEntry {
                max_ping_ms: 100,
                region_ping_ms: BTreeMap::from([("local".into(), 25)]),
                ..Default::default()
            };
            social::apply(
                &pool,
                player,
                A::Ready {
                    check: check.clone(),
                    preferences,
                },
                None,
            )
            .await
            .unwrap();
        }
        social::apply(
            &pool,
            alice_id,
            A::Launch {
                check: check.clone(),
            },
            None,
        )
        .await
        .unwrap();
        social::apply(&pool, alice_id, A::Launch { check }, None)
            .await
            .unwrap();
        assert!(storage::waiting(&pool).await?.is_empty());
        let room = storage::rooms(&pool).await?.pop().unwrap();
        assert!(room.coop);
        storage::publish(&pool, room.id, &vec![vec![7]; 10]).await?;
        assert_eq!(
            storage::assigned_seat(&pool, room.id, alice_id).await?,
            Some(0)
        );
        assert!(!storage::result(&pool, room.id, 0).await?);
        assert!(storage::finish_coop(&pool, room.id).await?);
        assert!(!storage::finish_coop(&pool, room.id).await?);
        assert!(!social::view(&pool, alice_id).await?.party.unwrap().queued);
        let results: i64 = sqlx::query_scalar("SELECT count(*) FROM match_results")
            .fetch_one(&pool)
            .await?;
        let standings: i64 = sqlx::query_scalar("SELECT count(*) FROM campaign_standings")
            .fetch_one(&pool)
            .await?;
        assert_eq!((results, standings), (0, 0));
        let rating: f64 = sqlx::query_scalar("SELECT rating FROM players WHERE id=$1")
            .bind(alice_id)
            .fetch_one(&pool)
            .await?;
        assert_eq!(rating, 25.0);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_active_matches_and_spectator_ticket_enforce_friendship() {
    use uuid::Uuid;
    test_database::run(|pool| async move {
        let now = storage::now();
        let alice = accounts::issue_session(&pool, "spec-alice", None, now)
            .await?
            .unwrap()
            .account
            .id;
        let bob = accounts::issue_session(&pool, "spec-bob", None, now)
            .await?
            .unwrap()
            .account
            .id;
        let stranger = accounts::issue_session(&pool, "spec-stranger", None, now)
            .await?
            .unwrap()
            .account
            .id;
        let (low, high) = if alice < bob {
            (alice, bob)
        } else {
            (bob, alice)
        };
        sqlx::query(
            "INSERT INTO friendships (low_player, high_player, requester, accepted)
             VALUES ($1, $2, $3, true)",
        )
        .bind(low)
        .bind(high)
        .bind(alice)
        .execute(&pool)
        .await?;
        let ticket_id = Uuid::new_v4();
        let res_id = Uuid::new_v4();
        sqlx::query("INSERT INTO tickets (id, expected_size, queued_at) VALUES ($1, 1, $2)")
            .bind(ticket_id)
            .bind(now - 60)
            .execute(&pool)
            .await?;
        sqlx::query(
            "INSERT INTO reservations (id, region, deadline, state, port, expires_at)
             VALUES ($1, 'us-east', $2, 'assigned', 7777, $3)",
        )
        .bind(res_id)
        .bind(now - 30)
        .bind(now + 600)
        .execute(&pool)
        .await?;
        sqlx::query(
            "INSERT INTO queue_players (player_id, ticket_id, preferences, flushed_at, reservation_id, seat, accepted)
             VALUES ($1, $2, '{}'::jsonb, $3, $4, 0, true)",
        )
        .bind(bob)
        .bind(ticket_id)
        .bind(now - 30)
        .bind(res_id)
        .execute(&pool)
        .await?;

        // Accepted friend sees the active match and receives a verifiable signed ticket.
        let alice_view = social::view(&pool, alice).await?;
        assert_eq!(alice_view.active_matches.len(), 1);
        assert_eq!(alice_view.active_matches[0].match_id, res_id.to_string());
        let spec = social::issue_spectator_ticket(&pool, alice, &res_id.to_string())
            .await
            .expect("accepted friend should get spectator ticket");
        assert_eq!(spec.port, 7777);
        assert_eq!(
            social::verify_spectator_token(&spec.token, &spec.match_id, now),
            Some(120)
        );

        // Stranger does NOT see the active match and cannot obtain a spectator ticket.
        let stranger_view = social::view(&pool, stranger).await?;
        assert!(stranger_view.active_matches.is_empty());
        assert!(
            social::issue_spectator_ticket(&pool, stranger, &res_id.to_string())
                .await
                .is_err()
        );
        // Invalid UUID is rejected.
        assert!(
            social::issue_spectator_ticket(&pool, alice, "not-a-uuid")
                .await
                .is_err()
        );
        Ok(())
    })
    .await
    .unwrap();
}
