use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use futures::future::BoxFuture;
use serde_json::{json, Value};

use super::types::PeerError;

pub type Answer = Result<Value, String>;

pub trait Relay: Send + Sync {
    fn knows(&self, key: &str) -> Option<(String, String)>;
    fn ask(
        &self,
        id: &str,
        path: &str,
        body: Value,
        wait: Duration,
    ) -> BoxFuture<'static, Result<Answer, String>>;
    fn errand(
        &self,
        id: &str,
        name: &str,
        args: Value,
    ) -> BoxFuture<'static, Result<Value, String>>;
}

static RELAY: RwLock<Option<Arc<dyn Relay>>> = RwLock::new(None);

pub fn set_relay(relay: Arc<dyn Relay>) {
    *RELAY.write().unwrap_or_else(|e| e.into_inner()) = Some(relay);
}

pub(super) struct Route {
    relay: Arc<dyn Relay>,
    pub id: String,
    pub name: String,
}

pub(super) fn route(key: &str) -> Option<Route> {
    let relay = RELAY
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .cloned()?;
    let (id, name) = relay.knows(key.trim())?;
    Some(Route { relay, id, name })
}

impl Route {
    pub async fn ask(
        &self,
        path: &str,
        body: &Value,
        wait: Duration,
    ) -> Result<(Value, u64), PeerError> {
        let start = Instant::now();
        let answer = self
            .relay
            .ask(&self.id, path, body.clone(), wait)
            .await
            .map_err(PeerError::Transport)?
            .map_err(|text| refusal(&text, &self.name))?;
        Ok((answer, start.elapsed().as_millis() as u64))
    }
}

pub async fn errand(key: &str, name: &str, args: Value) -> Result<Value, String> {
    match route(key) {
        Some(route) => route.relay.errand(&route.id, name, args).await,
        None => Err(PeerError::NotFound(key.to_string()).to_string()),
    }
}

pub fn told(error: &PeerError) -> String {
    error.to_error_json().to_string()
}

fn refusal(text: &str, name: &str) -> PeerError {
    match serde_json::from_str::<Value>(text) {
        Ok(body) if body["error"]["code"].is_string() => super::client::map_error(400, &body),
        _ => PeerError::RemoteStructured {
            code: "PEER_NOT_ALLOWED".into(),
            message: text.to_string(),
            retryable: false,
            next_step: format!(
                "open Computers in OmniGet, connect to {name} and ask for commands, or choose Always allow with commands on {name}"
            ),
        },
    }
}

pub(super) fn stamp(mut body: Value, fields: &[(&str, Value)]) -> Value {
    if let Some(map) = body.as_object_mut() {
        for (key, value) in fields {
            map.insert((*key).into(), value.clone());
        }
        return body;
    }
    json!({ "result": body })
}

#[cfg(test)]
pub(crate) use tests::use_test_desk;

#[cfg(test)]
mod tests {
    use super::super::{client, ExecRequest, PeerRecord, PeerStore};
    use super::*;

    const ASSIST: &str = "assist test desk";

    struct Desk;

    pub(crate) fn use_test_desk() {
        set_relay(Arc::new(Desk));
    }

    fn echo(path: &str, body: Value) -> Value {
        let mut answer = json!({ "ok": true, "path_asked": path, "asked": body });
        if body_op(&answer) == Some("screenshot") {
            for (key, value) in [
                ("width", json!(200)),
                ("height", json!(100)),
                ("format", json!("jpg")),
                ("base64", json!("/9j/4AAQ")),
                (
                    "bounds",
                    json!({ "x": 0.0, "y": 0.0, "w": 2000.0, "h": 1080.0 }),
                ),
            ] {
                answer[key] = value;
            }
        }
        answer
    }

    fn body_op(answer: &Value) -> Option<&str> {
        answer["asked"]["op"].as_str()
    }

    impl Relay for Desk {
        fn knows(&self, key: &str) -> Option<(String, String)> {
            if key.eq_ignore_ascii_case(ASSIST) {
                return Some((ASSIST.into(), ASSIST.into()));
            }
            key.eq_ignore_ascii_case("relay test desk")
                .then(|| ("pin-of-the-desk".into(), "Relay Test Desk".into()))
        }

        fn errand(
            &self,
            id: &str,
            name: &str,
            args: Value,
        ) -> BoxFuture<'static, Result<Value, String>> {
            let answer = json!({ "to": id, "errand": name, "args": args });
            Box::pin(async move { Ok(answer) })
        }

        fn ask(
            &self,
            id: &str,
            path: &str,
            body: Value,
            _wait: Duration,
        ) -> BoxFuture<'static, Result<Answer, String>> {
            let path = path.to_string();
            if id == ASSIST {
                return Box::pin(async move { Ok(Ok(echo(&path, body))) });
            }
            assert_eq!(id, "pin-of-the-desk");
            Box::pin(async move {
                Ok(match (path.as_str(), body["op"].as_str()) {
                    ("/remote/api/peer/ping", _) => Ok(json!({ "ok": true, "os": "windows" })),
                    ("/remote/api/peer/exec", Some("shell")) => {
                        Ok(json!({ "ok": true, "stdout": body["command"] }))
                    }
                    ("/remote/api/peer/exec", Some("read")) => {
                        Err(told(&PeerError::InvalidInput("path is required".into())))
                    }
                    ("/remote/api/peer/exec", Some("write")) => {
                        return Err("the computer did not answer".into())
                    }
                    ("/remote/api/peer/desktop", _) => {
                        Err("This computer only lets you look".into())
                    }
                    _ => Err(told(&PeerError::KillSwitchActive("paused".into()))),
                })
            })
        }
    }

    #[tokio::test]
    async fn computers_on_the_network_answer_the_same_calls_as_paired_ones() {
        use_test_desk();
        let folder = std::env::temp_dir().join(format!("omniget-relay-{}", uuid::Uuid::new_v4()));
        let store = PeerStore::open(folder.join("peers.json"));
        let ask = |op: &str| ExecRequest {
            op: op.into(),
            command: Some("hostname".into()),
            ..Default::default()
        };

        let ping = client::ping_peer(&store, "relay test desk").await.unwrap();
        assert_eq!(ping["peerName"], "Relay Test Desk");
        assert_eq!(ping["peerId"], "pin-of-the-desk");
        assert!(ping["rttMs"].is_u64());

        let ran = client::exec_peer(&store, "Relay Test Desk", &ask("shell"))
            .await
            .unwrap();
        assert_eq!(ran["stdout"], "hostname");
        assert_eq!(ran["peer"], "Relay Test Desk");

        let bad = client::exec_peer(&store, "Relay Test Desk", &ask("read"))
            .await
            .unwrap_err();
        assert_eq!(bad.code(), "PEER_INVALID_INPUT");
        assert_eq!(bad.to_string(), "PEER_INVALID_INPUT: path is required");

        let away = client::exec_peer(&store, "Relay Test Desk", &ask("write"))
            .await
            .unwrap_err();
        assert!(matches!(away, PeerError::Transport(_)) && away.retryable());

        let looking = client::desktop_peer(
            &store,
            "Relay Test Desk",
            &json!({ "op": "act", "action": "click" }),
        )
        .await
        .unwrap_err();
        assert_eq!(looking.code(), "PEER_NOT_ALLOWED");
        assert!(looking.next_step().contains("Always allow"));

        let paused = client::exec_peer(&store, "Relay Test Desk", &ask("ls"))
            .await
            .unwrap_err();
        assert!(matches!(paused, PeerError::KillSwitchActive(_)));

        let posing = store
            .upsert(PeerRecord {
                id: "old".into(),
                name: "Old laptop".into(),
                base_url: "127.0.0.1:9".into(),
                pin: format!("sha256/{}=", "A".repeat(43)),
                token: "token".into(),
                scope: "drive".into(),
                hostname: Some("Relay Test Desk".into()),
                os: None,
                arch: None,
                paired_at: String::new(),
                last_seen_ms: None,
            })
            .unwrap();
        assert_eq!(posing.name, "Old laptop");
        let ping = client::ping_peer(&store, "relay test desk").await.unwrap();
        assert_eq!(ping["peerId"], "pin-of-the-desk");
        std::fs::remove_dir_all(&folder).unwrap();

        let nobody = client::ping_peer(&store, "somebody else")
            .await
            .unwrap_err();
        assert!(matches!(nobody, PeerError::NotFound(_)));
        assert!(!folder.exists());
    }
}
