use std::{
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use steamworks::{AuthTicket, Client, TicketForWebApiResponse};

use super::{AccountClient, ProviderFailure, Update, requested_claim};

const SERVICE: &str = "AzurePlayFab";
static STEAM: Mutex<Option<Client>> = Mutex::new(None);

impl AccountClient {
    pub(super) fn steam_sign_in(&self, create: bool, claim: bool) -> Result<Update, String> {
        let steam = WebTicket::request()?;
        let reply = self.provider_request(
            "LoginWithSteam",
            login_body(&self.title, &steam.encoded, create),
            None,
        );
        let data = match reply {
            Err(ProviderFailure::Rejected(Some(code))) if !create && steam_unlinked(&code) => {
                return Ok(Update::SteamUnlinked);
            }
            other => other.map_err(steam_failure)?,
        };
        let ticket = data.ticket()?;
        let session = self.exchange(ticket.clone(), requested_claim(claim)?)?;
        Ok(Update::SteamSignedIn(session, ticket))
    }

    pub(super) fn link_steam(
        &self,
        email: &str,
        password: &str,
        claim: bool,
    ) -> Result<Update, String> {
        let ticket = self.email_ticket(email, password, false)?;
        self.link_verified_steam_account(ticket, requested_claim(claim)?, |ticket| {
            let steam = WebTicket::request()?;
            self.provider_request("LinkSteamAccount", link_body(&steam.encoded), Some(ticket))
                .map(|_| ())
                .map_err(steam_failure)
        })
    }

    fn link_verified_steam_account(
        &self,
        ticket: String,
        legacy_credential: Option<String>,
        link: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<Update, String> {
        let session = self.exchange(ticket.clone(), legacy_credential)?;
        if let Err(error) = link(&ticket) {
            let _ = self.revoke_session(&session.access_token);
            return Err(error);
        }
        Ok(Update::SignedIn(session))
    }

    pub(super) fn add_standalone(
        &self,
        email: &str,
        password: &str,
        ticket: &str,
    ) -> Result<Update, String> {
        let suffix = uuid::Uuid::new_v4().simple().to_string();
        let reply = self.provider_request(
            "AddUsernamePassword",
            json!({"Username": format!("cw{}", &suffix[..16]), "Email": email.trim(), "Password": password}),
            Some(ticket),
        );
        match reply {
            Err(ProviderFailure::Rejected(Some(code))) if code == "AccountAlreadyLinked" => Err(
                "This account already has standalone credentials. Use password recovery if needed."
                    .into(),
            ),
            Err(ProviderFailure::Rejected(Some(code)))
                if matches!(
                    code.as_str(),
                    "InvalidSessionTicket" | "SessionTicketExpired"
                ) =>
            {
                Err("Sign out and sign back in with Steam before adding an email address.".into())
            }
            other => other
                .map(|_| Update::StandaloneAdded)
                .map_err(ProviderFailure::message),
        }
    }
}

fn login_body(title: &str, steam_ticket: &str, create: bool) -> Value {
    json!({"TitleId": title, "SteamTicket": steam_ticket, "TicketIsServiceSpecific": true, "CreateAccount": create})
}

fn link_body(steam_ticket: &str) -> Value {
    json!({"SteamTicket": steam_ticket, "TicketIsServiceSpecific": true, "ForceLink": false})
}

fn steam_unlinked(code: &str) -> bool {
    code == "AccountNotFound"
}

fn steam_failure(failure: ProviderFailure) -> String {
    if let ProviderFailure::Rejected(Some(code)) = &failure {
        match code.as_str() {
            "AccountAlreadyLinked" | "LinkedAccountAlreadyClaimed" =>
                return "This Steam account or Crosswinds account already has a link.".into(),
            "InvalidSteamTicket" | "SteamUserNotFound" =>
                return "PlayFab could not verify your Steam ticket. Check that Steam is signed in and try again.".into(),
            "SteamNotEnabledForTitle" =>
                return "Steam sign-in is unavailable for this PlayFab title.".into(),
            _ => {}
        }
    }
    failure.message()
}

struct WebTicket {
    client: Client,
    handle: AuthTicket,
    encoded: String,
}

impl WebTicket {
    fn request() -> Result<Self, String> {
        let mut steam = STEAM
            .lock()
            .map_err(|_| "Steam could not be initialized.")?;
        if steam.is_none() {
            let client = Client::init()
                .map_err(|_| "Open Steam and launch Crosswinds from Steam to sign in.")?;
            *steam = Some(client);
        }
        let client = steam.as_ref().expect("initialized Steam client").clone();
        let (sender, receiver) = mpsc::channel();
        let _callback = client.register_callback(move |reply: TicketForWebApiResponse| {
            let _ = sender.send(reply);
        });
        let handle = client
            .user()
            .authentication_session_ticket_for_webapi(SERVICE);
        let mut ticket = Self {
            client,
            handle,
            encoded: String::new(),
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            ticket.client.run_callbacks();
            for reply in receiver
                .try_iter()
                .filter(|reply| reply.ticket_handle == handle)
            {
                reply
                    .result
                    .map_err(|_| "Steam could not issue a sign-in ticket.")?;
                ticket.encoded = encode_ticket(&reply.ticket, reply.ticket_len)
                    .ok_or("Steam returned an invalid sign-in ticket.")?;
                return Ok(ticket);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err("Steam did not return a sign-in ticket before the request timed out.".into())
    }
}

impl Drop for WebTicket {
    fn drop(&mut self) {
        self.client.user().cancel_authentication_ticket(self.handle);
    }
}

fn encode_ticket(bytes: &[u8], length: i32) -> Option<String> {
    let length = usize::try_from(length).ok().filter(|&length| length > 0)?;
    let bytes = bytes.get(..length)?;
    let hex = b"0123456789abcdef";
    let mut result = String::with_capacity(length * 2);
    for &byte in bytes {
        result.push(hex[usize::from(byte >> 4)] as char);
        result.push(hex[usize::from(byte & 15)] as char);
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    fn matchmaker(
        replies: Vec<(&'static str, Value)>,
    ) -> (AccountClient, thread::JoinHandle<Vec<(String, Value)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, body) in replies {
                let deadline = Instant::now() + Duration::from_secs(3);
                let (mut socket, _) = loop {
                    match listener.accept() {
                        Ok(connection) => break connection,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline, "expected a matchmaker request");
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(error) => panic!("matchmaker test socket: {error}"),
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut reader = BufReader::new(&mut socket);
                let mut headers = String::new();
                loop {
                    let mut line = String::new();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    headers.push_str(&line);
                }
                let length = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                let mut request = vec![0; length];
                reader.read_exact(&mut request).unwrap();
                requests.push((
                    headers,
                    serde_json::from_slice(&request).unwrap_or(Value::Null),
                ));
                let body = if status == "204 No Content" {
                    String::new()
                } else {
                    body.to_string()
                };
                write!(socket, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            requests
        });
        (
            AccountClient {
                title: "TEST".into(),
                endpoint,
                agent: ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(2)))
                    .http_status_as_error(false)
                    .build()
                    .into(),
            },
            server,
        )
    }

    fn session_response() -> Value {
        json!({
            "access_token": "fixture-session", "expires_at": "2026-12-06T12:00:00Z",
            "player": {
                "player_id": "fixture-player", "display_name": "Gale",
                "public_tag": "000042", "handle": "Gale#000042",
            },
        })
    }

    #[test]
    fn rejected_crosswinds_claim_does_not_link_the_steam_account() {
        let (client, server) = matchmaker(vec![(
            "409 Conflict",
            json!({
                "code": "claim_conflict", "message": "This installation cannot be linked.",
            }),
        )]);
        let result = client.link_verified_steam_account(
            "provider-session".into(),
            Some("fixture-installation".into()),
            |_| panic!("linking must follow a successful Crosswinds exchange"),
        );
        assert_eq!(
            result.err().as_deref(),
            Some("This installation cannot be linked.")
        );
        let requests = server.join().unwrap();
        assert!(requests[0].0.starts_with("POST /v1/auth/session "));
        assert_eq!(
            requests[0].1,
            json!({
                "playfab_session_ticket": "provider-session",
                "legacy_credential": "fixture-installation",
            })
        );
    }

    #[test]
    fn linking_returns_the_verified_session_or_revokes_it_on_failure() {
        let (client, server) = matchmaker(vec![("200 OK", session_response())]);
        let result = client
            .link_verified_steam_account("provider-session".into(), None, |ticket| {
                assert_eq!(ticket, "provider-session");
                Ok(())
            })
            .unwrap();
        assert!(
            matches!(result, Update::SignedIn(session) if session.player.handle == "Gale#000042")
        );
        server.join().unwrap();

        let (client, server) = matchmaker(vec![
            ("200 OK", session_response()),
            ("204 No Content", Value::Null),
        ]);
        let result = client.link_verified_steam_account("provider-session".into(), None, |_| {
            Err("Steam link failed".into())
        });
        assert_eq!(result.err().as_deref(), Some("Steam link failed"));
        let requests = server.join().unwrap();
        assert!(requests[1].0.starts_with("DELETE /v1/auth/session "));
        assert!(
            requests[1]
                .0
                .to_ascii_lowercase()
                .contains("authorization: bearer fixture-session")
        );
    }

    #[test]
    fn steam_ticket_hex_preserves_leading_zeroes_and_ignores_the_unused_buffer() {
        assert_eq!(
            encode_ticket(&[0x00, 0x08, 0xe6, 0xff], 3).as_deref(),
            Some("0008e6")
        );
        for invalid in [-1, 0, 5] {
            assert!(encode_ticket(&[0; 4], invalid).is_none());
        }
    }

    #[test]
    fn linking_uses_service_specific_tickets_and_never_transfers_an_account() {
        assert_eq!(
            login_body("ABC", "0008", false),
            json!({
                "TitleId": "ABC", "SteamTicket": "0008", "TicketIsServiceSpecific": true, "CreateAccount": false
            })
        );
        assert_eq!(login_body("ABC", "0008", true)["CreateAccount"], true);
        assert_eq!(
            link_body("f3"),
            json!({
                "SteamTicket": "f3", "TicketIsServiceSpecific": true, "ForceLink": false
            })
        );
        assert!(steam_unlinked("AccountNotFound"));
        for error in [
            "InvalidSteamTicket",
            "SteamUserNotFound",
            "SteamNotEnabledForTitle",
            "LinkedAccountAlreadyClaimed",
        ] {
            assert!(!steam_unlinked(error));
        }
    }

    #[test]
    fn steam_link_conflicts_have_a_stable_message() {
        for code in ["AccountAlreadyLinked", "LinkedAccountAlreadyClaimed"] {
            assert_eq!(
                steam_failure(ProviderFailure::Rejected(Some(code.into()))),
                "This Steam account or Crosswinds account already has a link."
            );
        }
    }
}
