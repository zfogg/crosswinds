use std::collections::BTreeMap;

use crosswinds_matchmaker::{accounts, social, storage};
use crosswinds_protocol::{matchmaking::QueueEntry, social::SocialAction as A};

#[path = "support/postgres.rs"]
mod test_database;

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
