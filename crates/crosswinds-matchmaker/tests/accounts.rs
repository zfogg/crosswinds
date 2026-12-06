use crosswinds_matchmaker::{accounts, storage};
use uuid::Uuid;

#[path = "support/postgres.rs"]
mod test_database;

#[tokio::test]
async fn postgres_claim_preserves_rating_and_match_history_and_rejects_other_owners() {
    test_database::run(|pool| async move {
        let legacy = Uuid::new_v4();
        let id = storage::identify(&pool, legacy).await?;
        sqlx::query("UPDATE players SET rating = 32.5 WHERE id = $1")
            .bind(id)
            .execute(&pool)
            .await?;

        let match_id = Uuid::new_v4();
        let mut seats = std::array::from_fn::<_, 10, _>(|_| Uuid::new_v4());
        seats[0] = id;
        sqlx::query("INSERT INTO reservations (id, region, deadline, state) VALUES ($1, 'test', 0, 'finished')")
            .bind(match_id)
            .execute(&pool)
            .await?;
        sqlx::query("INSERT INTO match_results (match_id, winning_team, seats) VALUES ($1, 0, $2)")
            .bind(match_id)
            .bind(seats.as_slice())
            .execute(&pool)
            .await?;

        let (first, retry) = tokio::join!(
            accounts::issue_session(&pool, "original", Some(legacy), 10),
            accounts::issue_session(&pool, "original", Some(legacy), 10)
        );
        let first = first?.unwrap();
        let retry = retry?.unwrap();
        assert_eq!(first.account.id, id);
        assert_eq!(retry.account.id, id);
        assert_eq!(first.account.profile(), retry.account.profile());
        assert_ne!(first.token, retry.token);
        assert!(accounts::issue_session(&pool, "different", Some(legacy), 10).await?.is_none());
        assert!(accounts::issue_session(&pool, "unknown", Some(Uuid::new_v4()), 10).await?.is_none());
        let other = Uuid::new_v4();
        storage::identify(&pool, other).await?;
        assert!(accounts::issue_session(&pool, "original", Some(other), 10).await?.is_none());

        let rating: f64 = sqlx::query_scalar("SELECT rating FROM players WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await?;
        assert_eq!(rating, 32.5);
        let recorded: Vec<Uuid> = sqlx::query_scalar("SELECT seats FROM match_results WHERE match_id = $1")
            .bind(match_id)
            .fetch_one(&pool)
            .await?;
        assert_eq!(recorded, seats);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_racing_first_sign_ins_keep_one_profile_and_independent_sessions() {
    test_database::run(|pool| async move {
        let (first, concurrent) = tokio::join!(
            accounts::issue_session(&pool, "same-player", None, 100),
            accounts::issue_session(&pool, "same-player", None, 100)
        );
        let first = first?.unwrap();
        let concurrent = concurrent?.unwrap();
        let id = first.account.id;
        assert_eq!(id, concurrent.account.id);
        assert_eq!(first.expires_at, 43_300);
        assert_eq!(
            accounts::authenticate(&pool, &first.token, 43_299)
                .await?
                .unwrap()
                .id,
            id
        );
        assert!(
            accounts::authenticate(&pool, &first.token, 43_300)
                .await?
                .is_none()
        );
        assert!(
            accounts::authenticate(&pool, "not-a-session", 101)
                .await?
                .is_none()
        );

        let before = first.account.profile();
        let renamed = accounts::rename(&pool, id, "  Stormcrow  ")
            .await?
            .unwrap()
            .profile();
        assert_eq!(renamed.public_tag, before.public_tag);
        assert_eq!(renamed.handle, format!("Stormcrow#{}", before.public_tag));
        let someone_else = accounts::issue_session(&pool, "other", None, 100)
            .await?
            .unwrap();
        let duplicate = accounts::rename(&pool, someone_else.account.id, "Stormcrow")
            .await?
            .unwrap()
            .profile();
        assert_ne!(duplicate.handle, renamed.handle);
        assert!(accounts::rename(&pool, id, "invalid#name").await?.is_none());

        assert!(accounts::revoke(&pool, &first.token, 101).await?);
        assert!(!accounts::revoke(&pool, &first.token, 101).await?);
        assert!(
            accounts::authenticate(&pool, &first.token, 101)
                .await?
                .is_none()
        );
        assert_eq!(
            accounts::authenticate(&pool, &concurrent.token, 101)
                .await?
                .unwrap()
                .profile(),
            renamed
        );
        Ok(())
    })
    .await
    .unwrap();
}
