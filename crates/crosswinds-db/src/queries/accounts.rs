// This file was generated with `cornucopia`. Do not modify.

#[derive(Debug)]
pub struct CreateAccountPlayerParams<T1: crate::StringSql> {
    pub id: uuid::Uuid,
    pub playfab_id: Option<T1>,
}
#[derive(Debug)]
pub struct CreateAccountSessionParams<T1: crate::BytesSql> {
    pub token_digest: T1,
    pub player_id: uuid::Uuid,
    pub expires_at: i64,
}
#[derive(Debug)]
pub struct ClaimLegacyPlayerAccountParams<T1: crate::StringSql> {
    pub playfab_id: Option<T1>,
    pub id: uuid::Uuid,
}
#[derive(Debug)]
pub struct AuthenticateAccountSessionParams<T1: crate::BytesSql> {
    pub token_digest: T1,
    pub now: i64,
}
#[derive(Debug)]
pub struct RenewAccountSessionParams<T1: crate::BytesSql> {
    pub new_expires_at: i64,
    pub token_digest: T1,
    pub now: i64,
}
#[derive(Debug)]
pub struct RevokeAccountSessionParams<T1: crate::BytesSql> {
    pub token_digest: T1,
    pub now: i64,
}
#[derive(Debug)]
pub struct RenameAccountPlayerParams<T1: crate::StringSql> {
    pub display_name: Option<T1>,
    pub id: uuid::Uuid,
}
#[derive(Debug, Clone, PartialEq)]
pub struct GetPlayerByPlayfabId {
    pub id: uuid::Uuid,
    pub display_name: String,
    pub public_tag: i64,
}
pub struct GetPlayerByPlayfabIdBorrowed<'a> {
    pub id: uuid::Uuid,
    pub display_name: &'a str,
    pub public_tag: i64,
}
impl<'a> From<GetPlayerByPlayfabIdBorrowed<'a>> for GetPlayerByPlayfabId {
    fn from(
        GetPlayerByPlayfabIdBorrowed {
            id,
            display_name,
            public_tag,
        }: GetPlayerByPlayfabIdBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            public_tag,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct CreateAccountPlayer {
    pub id: uuid::Uuid,
    pub display_name: String,
    pub public_tag: i64,
}
pub struct CreateAccountPlayerBorrowed<'a> {
    pub id: uuid::Uuid,
    pub display_name: &'a str,
    pub public_tag: i64,
}
impl<'a> From<CreateAccountPlayerBorrowed<'a>> for CreateAccountPlayer {
    fn from(
        CreateAccountPlayerBorrowed {
            id,
            display_name,
            public_tag,
        }: CreateAccountPlayerBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            public_tag,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct LockPlayerByCredentialForClaim {
    pub id: uuid::Uuid,
    pub playfab_id: Option<String>,
}
pub struct LockPlayerByCredentialForClaimBorrowed<'a> {
    pub id: uuid::Uuid,
    pub playfab_id: Option<&'a str>,
}
impl<'a> From<LockPlayerByCredentialForClaimBorrowed<'a>> for LockPlayerByCredentialForClaim {
    fn from(
        LockPlayerByCredentialForClaimBorrowed {
            id,
            playfab_id,
        }: LockPlayerByCredentialForClaimBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            playfab_id: playfab_id.map(|v| v.into()),
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ClaimLegacyPlayerAccount {
    pub id: uuid::Uuid,
    pub display_name: String,
    pub public_tag: i64,
}
pub struct ClaimLegacyPlayerAccountBorrowed<'a> {
    pub id: uuid::Uuid,
    pub display_name: &'a str,
    pub public_tag: i64,
}
impl<'a> From<ClaimLegacyPlayerAccountBorrowed<'a>> for ClaimLegacyPlayerAccount {
    fn from(
        ClaimLegacyPlayerAccountBorrowed {
            id,
            display_name,
            public_tag,
        }: ClaimLegacyPlayerAccountBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            public_tag,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct AuthenticateAccountSession {
    pub id: uuid::Uuid,
    pub display_name: String,
    pub public_tag: i64,
    pub expires_at: i64,
}
pub struct AuthenticateAccountSessionBorrowed<'a> {
    pub id: uuid::Uuid,
    pub display_name: &'a str,
    pub public_tag: i64,
    pub expires_at: i64,
}
impl<'a> From<AuthenticateAccountSessionBorrowed<'a>> for AuthenticateAccountSession {
    fn from(
        AuthenticateAccountSessionBorrowed {
            id,
            display_name,
            public_tag,
            expires_at,
        }: AuthenticateAccountSessionBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            public_tag,
            expires_at,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct RenameAccountPlayer {
    pub id: uuid::Uuid,
    pub display_name: String,
    pub public_tag: i64,
}
pub struct RenameAccountPlayerBorrowed<'a> {
    pub id: uuid::Uuid,
    pub display_name: &'a str,
    pub public_tag: i64,
}
impl<'a> From<RenameAccountPlayerBorrowed<'a>> for RenameAccountPlayer {
    fn from(
        RenameAccountPlayerBorrowed {
            id,
            display_name,
            public_tag,
        }: RenameAccountPlayerBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            display_name: display_name.into(),
            public_tag,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListRoomProfiles {
    pub seat: i16,
    pub display_name: String,
    pub public_tag: i64,
}
pub struct ListRoomProfilesBorrowed<'a> {
    pub seat: i16,
    pub display_name: &'a str,
    pub public_tag: i64,
}
impl<'a> From<ListRoomProfilesBorrowed<'a>> for ListRoomProfiles {
    fn from(
        ListRoomProfilesBorrowed {
            seat,
            display_name,
            public_tag,
        }: ListRoomProfilesBorrowed<'a>,
    ) -> Self {
        Self {
            seat,
            display_name: display_name.into(),
            public_tag,
        }
    }
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
pub struct BoolQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<bool, tokio_postgres::Error>,
    mapper: fn(bool) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> BoolQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(bool) -> R) -> BoolQuery<'c, 'a, 's, C, R, N> {
        BoolQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct GetPlayerByPlayfabIdQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<GetPlayerByPlayfabIdBorrowed, tokio_postgres::Error>,
    mapper: fn(GetPlayerByPlayfabIdBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetPlayerByPlayfabIdQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetPlayerByPlayfabIdBorrowed) -> R,
    ) -> GetPlayerByPlayfabIdQuery<'c, 'a, 's, C, R, N> {
        GetPlayerByPlayfabIdQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct CreateAccountPlayerQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<CreateAccountPlayerBorrowed, tokio_postgres::Error>,
    mapper: fn(CreateAccountPlayerBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> CreateAccountPlayerQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(CreateAccountPlayerBorrowed) -> R,
    ) -> CreateAccountPlayerQuery<'c, 'a, 's, C, R, N> {
        CreateAccountPlayerQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct LockPlayerByCredentialForClaimQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(
        &tokio_postgres::Row,
    ) -> Result<LockPlayerByCredentialForClaimBorrowed, tokio_postgres::Error>,
    mapper: fn(LockPlayerByCredentialForClaimBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> LockPlayerByCredentialForClaimQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(LockPlayerByCredentialForClaimBorrowed) -> R,
    ) -> LockPlayerByCredentialForClaimQuery<'c, 'a, 's, C, R, N> {
        LockPlayerByCredentialForClaimQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct ClaimLegacyPlayerAccountQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<ClaimLegacyPlayerAccountBorrowed, tokio_postgres::Error>,
    mapper: fn(ClaimLegacyPlayerAccountBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ClaimLegacyPlayerAccountQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ClaimLegacyPlayerAccountBorrowed) -> R,
    ) -> ClaimLegacyPlayerAccountQuery<'c, 'a, 's, C, R, N> {
        ClaimLegacyPlayerAccountQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct AuthenticateAccountSessionQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(
        &tokio_postgres::Row,
    ) -> Result<AuthenticateAccountSessionBorrowed, tokio_postgres::Error>,
    mapper: fn(AuthenticateAccountSessionBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> AuthenticateAccountSessionQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(AuthenticateAccountSessionBorrowed) -> R,
    ) -> AuthenticateAccountSessionQuery<'c, 'a, 's, C, R, N> {
        AuthenticateAccountSessionQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct RenameAccountPlayerQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<RenameAccountPlayerBorrowed, tokio_postgres::Error>,
    mapper: fn(RenameAccountPlayerBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> RenameAccountPlayerQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(RenameAccountPlayerBorrowed) -> R,
    ) -> RenameAccountPlayerQuery<'c, 'a, 's, C, R, N> {
        RenameAccountPlayerQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct ListRoomProfilesQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<ListRoomProfilesBorrowed, tokio_postgres::Error>,
    mapper: fn(ListRoomProfilesBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListRoomProfilesQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListRoomProfilesBorrowed) -> R,
    ) -> ListRoomProfilesQuery<'c, 'a, 's, C, R, N> {
        ListRoomProfilesQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct LockPlayfabSignInStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn lock_playfab_sign_in() -> LockPlayfabSignInStmt {
    LockPlayfabSignInStmt(
        "WITH lock AS ( SELECT pg_advisory_xact_lock(hashtextextended($1::text, 43524401760413)) ) SELECT true AS locked FROM lock",
        None,
    )
}
impl LockPlayfabSignInStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        playfab_id: &'a T1,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 1> {
        BoolQuery {
            client,
            params: [playfab_id],
            typed_params: Some([(playfab_id, postgres_types::Type::TEXT)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct GetPlayerByPlayfabIdStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_player_by_playfab_id() -> GetPlayerByPlayfabIdStmt {
    GetPlayerByPlayfabIdStmt(
        "SELECT id, display_name, public_tag FROM players WHERE playfab_id = $1",
        None,
    )
}
impl GetPlayerByPlayfabIdStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        playfab_id: &'a Option<T1>,
    ) -> GetPlayerByPlayfabIdQuery<'c, 'a, 's, C, GetPlayerByPlayfabId, 1> {
        GetPlayerByPlayfabIdQuery {
            client,
            params: [playfab_id],
            typed_params: Some([(playfab_id, postgres_types::Type::TEXT)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetPlayerByPlayfabIdBorrowed, tokio_postgres::Error> {
                Ok(GetPlayerByPlayfabIdBorrowed {
                    id: row.try_get(0)?,
                    display_name: row.try_get(1)?,
                    public_tag: row.try_get(2)?,
                })
            },
            mapper: |it| GetPlayerByPlayfabId::from(it),
        }
    }
}
pub struct CreateAccountPlayerStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn create_account_player() -> CreateAccountPlayerStmt {
    CreateAccountPlayerStmt(
        "WITH tag AS ( SELECT nextval('player_public_tags') AS public_tag ) INSERT INTO players ( id, playfab_id, display_name, public_tag ) SELECT $1, $2, 'Player' || public_tag, public_tag FROM tag RETURNING id, display_name, public_tag",
        None,
    )
}
impl CreateAccountPlayerStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
        playfab_id: &'a Option<T1>,
    ) -> CreateAccountPlayerQuery<'c, 'a, 's, C, CreateAccountPlayer, 2> {
        CreateAccountPlayerQuery {
            client,
            params: [id, playfab_id],
            typed_params: Some([
                (id, postgres_types::Type::UUID),
                (playfab_id, postgres_types::Type::TEXT),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<CreateAccountPlayerBorrowed, tokio_postgres::Error> {
                Ok(CreateAccountPlayerBorrowed {
                    id: row.try_get(0)?,
                    display_name: row.try_get(1)?,
                    public_tag: row.try_get(2)?,
                })
            },
            mapper: |it| CreateAccountPlayer::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        CreateAccountPlayerParams<T1>,
        CreateAccountPlayerQuery<'c, 'a, 's, C, CreateAccountPlayer, 2>,
        C,
    > for CreateAccountPlayerStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a CreateAccountPlayerParams<T1>,
    ) -> CreateAccountPlayerQuery<'c, 'a, 's, C, CreateAccountPlayer, 2> {
        self.bind(client, &params.id, &params.playfab_id)
    }
}
pub struct CreateAccountSessionStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn create_account_session() -> CreateAccountSessionStmt {
    CreateAccountSessionStmt(
        "INSERT INTO account_sessions ( token_digest, player_id, expires_at ) VALUES ( $1, $2, $3 )",
        None,
    )
}
impl CreateAccountSessionStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::BytesSql>(
        &'s self,
        client: &'c C,
        token_digest: &'a T1,
        player_id: &'a uuid::Uuid,
        expires_at: &'a i64,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (token_digest, postgres_types::Type::BYTEA),
                (player_id, postgres_types::Type::UUID),
                (expires_at, postgres_types::Type::INT8),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[token_digest, player_id, expires_at],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::BytesSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        CreateAccountSessionParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for CreateAccountSessionStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a CreateAccountSessionParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.token_digest,
            &params.player_id,
            &params.expires_at,
        ))
    }
}
pub struct LockPlayerByCredentialForClaimStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn lock_player_by_credential_for_claim() -> LockPlayerByCredentialForClaimStmt {
    LockPlayerByCredentialForClaimStmt(
        "SELECT id, playfab_id FROM players WHERE credential = $1 FOR UPDATE",
        None,
    )
}
impl LockPlayerByCredentialForClaimStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::BytesSql>(
        &'s self,
        client: &'c C,
        credential: &'a Option<T1>,
    ) -> LockPlayerByCredentialForClaimQuery<'c, 'a, 's, C, LockPlayerByCredentialForClaim, 1> {
        LockPlayerByCredentialForClaimQuery {
            client,
            params: [credential],
            typed_params: Some([(credential, postgres_types::Type::BYTEA)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row: &tokio_postgres::Row| -> Result<
                LockPlayerByCredentialForClaimBorrowed,
                tokio_postgres::Error,
            > {
                Ok(LockPlayerByCredentialForClaimBorrowed {
                    id: row.try_get(0)?,
                    playfab_id: row.try_get(1)?,
                })
            },
            mapper: |it| LockPlayerByCredentialForClaim::from(it),
        }
    }
}
pub struct ClaimLegacyPlayerAccountStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn claim_legacy_player_account() -> ClaimLegacyPlayerAccountStmt {
    ClaimLegacyPlayerAccountStmt(
        "WITH tag AS ( SELECT nextval('player_public_tags') AS public_tag ) UPDATE players SET playfab_id = $1, display_name = 'Player' || tag.public_tag, public_tag = tag.public_tag FROM tag WHERE id = $2 RETURNING id, display_name, players.public_tag",
        None,
    )
}
impl ClaimLegacyPlayerAccountStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        playfab_id: &'a Option<T1>,
        id: &'a uuid::Uuid,
    ) -> ClaimLegacyPlayerAccountQuery<'c, 'a, 's, C, ClaimLegacyPlayerAccount, 2> {
        ClaimLegacyPlayerAccountQuery {
            client,
            params: [playfab_id, id],
            typed_params: Some([
                (playfab_id, postgres_types::Type::TEXT),
                (id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ClaimLegacyPlayerAccountBorrowed, tokio_postgres::Error> {
                Ok(ClaimLegacyPlayerAccountBorrowed {
                    id: row.try_get(0)?,
                    display_name: row.try_get(1)?,
                    public_tag: row.try_get(2)?,
                })
            },
            mapper: |it| ClaimLegacyPlayerAccount::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ClaimLegacyPlayerAccountParams<T1>,
        ClaimLegacyPlayerAccountQuery<'c, 'a, 's, C, ClaimLegacyPlayerAccount, 2>,
        C,
    > for ClaimLegacyPlayerAccountStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ClaimLegacyPlayerAccountParams<T1>,
    ) -> ClaimLegacyPlayerAccountQuery<'c, 'a, 's, C, ClaimLegacyPlayerAccount, 2> {
        self.bind(client, &params.playfab_id, &params.id)
    }
}
pub struct AuthenticateAccountSessionStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn authenticate_account_session() -> AuthenticateAccountSessionStmt {
    AuthenticateAccountSessionStmt(
        "SELECT p.id, p.display_name, p.public_tag, s.expires_at FROM account_sessions s JOIN players p ON p.id = s.player_id WHERE s.token_digest = $1 AND s.expires_at > $2 AND p.playfab_id IS NOT NULL",
        None,
    )
}
impl AuthenticateAccountSessionStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::BytesSql>(
        &'s self,
        client: &'c C,
        token_digest: &'a T1,
        now: &'a i64,
    ) -> AuthenticateAccountSessionQuery<'c, 'a, 's, C, AuthenticateAccountSession, 2> {
        AuthenticateAccountSessionQuery {
            client,
            params: [token_digest, now],
            typed_params: Some([
                (token_digest, postgres_types::Type::BYTEA),
                (now, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<AuthenticateAccountSessionBorrowed, tokio_postgres::Error> {
                Ok(AuthenticateAccountSessionBorrowed {
                    id: row.try_get(0)?,
                    display_name: row.try_get(1)?,
                    public_tag: row.try_get(2)?,
                    expires_at: row.try_get(3)?,
                })
            },
            mapper: |it| AuthenticateAccountSession::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::BytesSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        AuthenticateAccountSessionParams<T1>,
        AuthenticateAccountSessionQuery<'c, 'a, 's, C, AuthenticateAccountSession, 2>,
        C,
    > for AuthenticateAccountSessionStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a AuthenticateAccountSessionParams<T1>,
    ) -> AuthenticateAccountSessionQuery<'c, 'a, 's, C, AuthenticateAccountSession, 2> {
        self.bind(client, &params.token_digest, &params.now)
    }
}
pub struct RenewAccountSessionStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn renew_account_session() -> RenewAccountSessionStmt {
    RenewAccountSessionStmt(
        "UPDATE account_sessions SET expires_at = $1 WHERE token_digest = $2 AND expires_at > $3 AND expires_at < $1",
        None,
    )
}
impl RenewAccountSessionStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::BytesSql>(
        &'s self,
        client: &'c C,
        new_expires_at: &'a i64,
        token_digest: &'a T1,
        now: &'a i64,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (new_expires_at, postgres_types::Type::INT8),
                (token_digest, postgres_types::Type::BYTEA),
                (now, postgres_types::Type::INT8),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[new_expires_at, token_digest, now],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::BytesSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        RenewAccountSessionParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for RenewAccountSessionStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a RenewAccountSessionParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.new_expires_at,
            &params.token_digest,
            &params.now,
        ))
    }
}
pub struct RevokeAccountSessionStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn revoke_account_session() -> RevokeAccountSessionStmt {
    RevokeAccountSessionStmt(
        "DELETE FROM account_sessions WHERE token_digest = $1 AND expires_at > $2",
        None,
    )
}
impl RevokeAccountSessionStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::BytesSql>(
        &'s self,
        client: &'c C,
        token_digest: &'a T1,
        now: &'a i64,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (token_digest, postgres_types::Type::BYTEA),
                (now, postgres_types::Type::INT8),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[token_digest, now],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::BytesSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        RevokeAccountSessionParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for RevokeAccountSessionStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a RevokeAccountSessionParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.token_digest, &params.now))
    }
}
pub struct ExpireAccountSessionsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn expire_account_sessions() -> ExpireAccountSessionsStmt {
    ExpireAccountSessionsStmt("DELETE FROM account_sessions WHERE expires_at <= $1", None)
}
impl ExpireAccountSessionsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        now: &'a i64,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(now, postgres_types::Type::INT8)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[now],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct RenameAccountPlayerStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn rename_account_player() -> RenameAccountPlayerStmt {
    RenameAccountPlayerStmt(
        "UPDATE players SET display_name = $1 WHERE id = $2 AND playfab_id IS NOT NULL RETURNING id, display_name, public_tag",
        None,
    )
}
impl RenameAccountPlayerStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        display_name: &'a Option<T1>,
        id: &'a uuid::Uuid,
    ) -> RenameAccountPlayerQuery<'c, 'a, 's, C, RenameAccountPlayer, 2> {
        RenameAccountPlayerQuery {
            client,
            params: [display_name, id],
            typed_params: Some([
                (display_name, postgres_types::Type::TEXT),
                (id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<RenameAccountPlayerBorrowed, tokio_postgres::Error> {
                Ok(RenameAccountPlayerBorrowed {
                    id: row.try_get(0)?,
                    display_name: row.try_get(1)?,
                    public_tag: row.try_get(2)?,
                })
            },
            mapper: |it| RenameAccountPlayer::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        RenameAccountPlayerParams<T1>,
        RenameAccountPlayerQuery<'c, 'a, 's, C, RenameAccountPlayer, 2>,
        C,
    > for RenameAccountPlayerStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a RenameAccountPlayerParams<T1>,
    ) -> RenameAccountPlayerQuery<'c, 'a, 's, C, RenameAccountPlayer, 2> {
        self.bind(client, &params.display_name, &params.id)
    }
}
pub struct ListRoomProfilesStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_room_profiles() -> ListRoomProfilesStmt {
    ListRoomProfilesStmt(
        "SELECT q.seat, p.display_name, p.public_tag FROM queue_players q JOIN players p ON p.id = q.player_id WHERE q.reservation_id = $1 AND q.seat IS NOT NULL AND p.playfab_id IS NOT NULL",
        None,
    )
}
impl ListRoomProfilesStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        reservation_id: &'a Option<uuid::Uuid>,
    ) -> ListRoomProfilesQuery<'c, 'a, 's, C, ListRoomProfiles, 1> {
        ListRoomProfilesQuery {
            client,
            params: [reservation_id],
            typed_params: Some([(reservation_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListRoomProfilesBorrowed, tokio_postgres::Error> {
                Ok(ListRoomProfilesBorrowed {
                    seat: row.try_get(0)?,
                    display_name: row.try_get(1)?,
                    public_tag: row.try_get(2)?,
                })
            },
            mapper: |it| ListRoomProfiles::from(it),
        }
    }
}
