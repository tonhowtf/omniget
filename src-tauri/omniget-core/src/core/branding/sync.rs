use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::brand::{fix_default, now_iso};
use super::merge::plan;
use super::store;

const SECRET_NS: &str = "branding";
const SECRET_ACCOUNT: &str = "blueperiod_session";
const COOKIE: &str = "bp_sessao";
const BRANDS_PATH: &str = "/api/branding/brandkit/marcas";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub url: String,
    pub user: String,
    pub last_sync: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub connected: bool,
    pub url: String,
    pub user: String,
    pub last_sync: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub pulled: usize,
    pub pushed: usize,
    pub deleted_remote: usize,
    pub dropped_local: usize,
    pub failed: Vec<String>,
    pub at: String,
}

fn conn_path() -> Option<PathBuf> {
    store::dir().map(|d| d.join("connection.json"))
}

pub fn read_connection() -> Connection {
    conn_path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_connection(c: &Connection) -> Result<(), String> {
    let path = conn_path().ok_or_else(|| "The app data folder could not be found.".to_string())?;
    let bytes = serde_json::to_vec_pretty(c).map_err(|e| e.to_string())?;
    crate::core::palette::store::write_atomic(&path, &bytes)
}

fn token() -> Option<String> {
    crate::core::secrets::get(SECRET_NS, SECRET_ACCOUNT)
        .ok()
        .flatten()
        .filter(|t| !t.is_empty())
}

pub fn status() -> Status {
    let c = read_connection();
    Status {
        connected: !c.url.is_empty() && token().is_some(),
        url: c.url,
        user: c.user,
        last_sync: c.last_sync,
        last_error: c.last_error,
    }
}

pub fn normalize_url(raw: &str) -> Result<String, String> {
    let s = raw.trim().trim_end_matches('/');
    let url = reqwest::Url::parse(s)
        .map_err(|_| "Type the full blueperiod address, starting with https://.".to_string())?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1"));
    if url.scheme() != "https" && !(local && url.scheme() == "http") {
        return Err("The blueperiod address must start with https://.".to_string());
    }
    Ok(s.to_string())
}

fn client() -> Result<reqwest::Client, String> {
    let b = reqwest::Client::builder().timeout(Duration::from_secs(30));
    crate::core::http_client::apply_global_proxy(b)
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

fn session_from(headers: &reqwest::header::HeaderMap) -> Option<String> {
    headers
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .find_map(|v| {
            let v = v.to_str().ok()?;
            let first = v.split(';').next()?.trim();
            let value = first.strip_prefix(COOKIE)?.strip_prefix('=')?;
            (!value.is_empty()).then(|| value.to_string())
        })
}

async fn error_text(r: reqwest::Response) -> String {
    let status = r.status();
    let body: Value = r.json().await.unwrap_or(Value::Null);
    match body["erro"].as_str() {
        Some(e) => e.to_string(),
        None => format!("blueperiod answered {status}."),
    }
}

pub async fn login_at(base: &str, user: &str, password: &str) -> Result<String, String> {
    let r = client()?
        .post(format!("{base}/api/entrar"))
        .header(reqwest::header::ORIGIN, base)
        .json(&json!({"usuario": user, "senha": password}))
        .send()
        .await
        .map_err(|e| format!("blueperiod could not be reached: {e}"))?;
    if !r.status().is_success() {
        return Err(error_text(r).await);
    }
    session_from(r.headers()).ok_or_else(|| "blueperiod signed in but sent no session.".to_string())
}

pub async fn connect(url: &str, user: &str, password: &str) -> Result<Status, String> {
    let base = normalize_url(url)?;
    let user = user.trim();
    if user.is_empty() || password.is_empty() {
        return Err("Type your blueperiod user and password.".to_string());
    }
    let t = login_at(&base, user, password).await?;
    crate::core::secrets::set(SECRET_NS, SECRET_ACCOUNT, &t)?;
    write_connection(&Connection {
        url: base,
        user: user.to_string(),
        last_sync: None,
        last_error: None,
    })?;
    Ok(status())
}

pub fn disconnect() -> Result<Status, String> {
    crate::core::secrets::delete(SECRET_NS, SECRET_ACCOUNT)?;
    let mut c = read_connection();
    c.last_error = None;
    write_connection(&c)?;
    Ok(status())
}

fn signed_out() -> String {
    "The blueperiod session ended. Sign in again in Branding.".to_string()
}

async fn fetch_remote(c: &reqwest::Client, base: &str, token: &str) -> Result<Vec<Value>, String> {
    let r = c
        .get(format!("{base}{BRANDS_PATH}"))
        .header(reqwest::header::COOKIE, format!("{COOKIE}={token}"))
        .send()
        .await
        .map_err(|e| format!("blueperiod could not be reached: {e}"))?;
    if r.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(signed_out());
    }
    if !r.status().is_success() {
        return Err(error_text(r).await);
    }
    let body: Value = r
        .json()
        .await
        .map_err(|e| format!("blueperiod sent an unexpected answer: {e}"))?;
    Ok(body["marcas"].as_array().cloned().unwrap_or_default())
}

async fn push_one(
    c: &reqwest::Client,
    base: &str,
    token: &str,
    b: &Value,
) -> Result<Option<String>, String> {
    let r = c
        .post(format!("{base}{BRANDS_PATH}"))
        .header(reqwest::header::ORIGIN, base)
        .header(reqwest::header::COOKIE, format!("{COOKIE}={token}"))
        .json(&json!({"id": b["id"], "slug": b["slug"], "nome": b["nome"], "dados": b}))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if r.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(signed_out());
    }
    if !r.status().is_success() {
        return Err(error_text(r).await);
    }
    let body: Value = r.json().await.unwrap_or(Value::Null);
    Ok(body["chaveMcp"].as_str().map(str::to_string))
}

async fn delete_one(c: &reqwest::Client, base: &str, token: &str, id: &str) -> Result<(), String> {
    let r = c
        .delete(format!("{base}{BRANDS_PATH}"))
        .header(reqwest::header::ORIGIN, base)
        .header(reqwest::header::COOKIE, format!("{COOKIE}={token}"))
        .json(&json!({"id": id}))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if r.status().is_success() {
        Ok(())
    } else {
        Err(error_text(r).await)
    }
}

fn synced_map(file: &Value) -> HashMap<String, String> {
    file["synced"]
        .as_object()
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

pub async fn sync_at(path: &Path, base: &str, token: &str) -> Result<Report, String> {
    let c = client()?;
    let remote = fetch_remote(&c, base, token).await?;
    let file = store::load_from(path)?.data;
    let local = file["brands"].as_array().cloned().unwrap_or_default();
    let p = plan(
        &local,
        &synced_map(&file),
        &ids(&file["tombstones"]),
        &remote,
    );

    let mut report = Report {
        at: now_iso(),
        ..Default::default()
    };
    let mut keys: HashMap<String, (String, Option<String>)> = HashMap::new();
    for b in &p.push {
        let id = b["id"].as_str().unwrap_or_default().to_string();
        match push_one(&c, base, token, b).await {
            Ok(key) => {
                report.pushed += 1;
                keys.insert(
                    id,
                    (b["alterado"].as_str().unwrap_or_default().to_string(), key),
                );
            }
            Err(e) if e == signed_out() => return Err(e),
            Err(e) => report
                .failed
                .push(format!("{}: {e}", b["nome"].as_str().unwrap_or("?"))),
        }
    }
    let mut deleted = Vec::new();
    for id in &p.delete_remote {
        match delete_one(&c, base, token, id).await {
            Ok(()) => deleted.push(id.clone()),
            Err(e) => report.failed.push(format!("{id}: {e}")),
        }
    }
    report.deleted_remote = deleted.len();
    let remote_ids: Vec<String> = remote
        .iter()
        .filter_map(|r| r["id"].as_str().map(str::to_string))
        .collect();

    store::update_at(path, |f| {
        let brands = f["brands"]
            .as_array_mut()
            .ok_or_else(|| "brands missing".to_string())?;
        for r in &p.pull {
            let id = r["id"].as_str().unwrap_or_default();
            match brands.iter().position(|b| b["id"].as_str() == Some(id)) {
                Some(i)
                    if brands[i]["alterado"].as_str().unwrap_or("")
                        > r["alterado"].as_str().unwrap_or("") => {}
                Some(i) => {
                    brands[i] = r.clone();
                    report.pulled += 1;
                }
                None => {
                    brands.push(r.clone());
                    report.pulled += 1;
                }
            }
        }
        let before = brands.len();
        brands.retain(|b| {
            let id = b["id"].as_str().unwrap_or_default();
            !p.drop_local.iter().any(|d| d == id) || keys.contains_key(id)
        });
        report.dropped_local = before - brands.len();
        for b in brands.iter_mut() {
            let id = b["id"].as_str().unwrap_or_default().to_string();
            if let Some((_, Some(key))) = keys.get(&id) {
                b["chaveMcp"] = Value::String(key.clone());
            }
        }
        fix_default(brands, None);
        let mut synced = serde_json::Map::new();
        for b in brands.iter() {
            let id = b["id"].as_str().unwrap_or_default().to_string();
            let at = b["alterado"].as_str().unwrap_or_default().to_string();
            let on_remote = remote_ids.contains(&id) || keys.contains_key(&id);
            let pushed_this = keys.get(&id).is_none_or(|(sent, _)| *sent == at);
            if on_remote && pushed_this {
                synced.insert(id, Value::String(at));
            }
        }
        f["synced"] = Value::Object(synced);
        let tombs: Vec<Value> = ids(&f["tombstones"])
            .into_iter()
            .filter(|id| {
                !deleted.contains(id)
                    && remote_ids.contains(id)
                    && !p.pull.iter().any(|r| r["id"].as_str() == Some(id))
            })
            .map(Value::String)
            .collect();
        f["tombstones"] = Value::Array(tombs);
        Ok(())
    })?;
    Ok(report)
}

pub async fn sync() -> Result<Report, String> {
    let mut c = read_connection();
    let t = token()
        .filter(|_| !c.url.is_empty())
        .ok_or_else(|| "Connect to blueperiod first, in Branding.".to_string())?;
    let path =
        store::store_path().ok_or_else(|| "The app data folder could not be found.".to_string())?;
    let out = sync_at(&path, &c.url, &t).await;
    match &out {
        Ok(r) => {
            c.last_sync = Some(r.at.clone());
            c.last_error = r.failed.first().cloned();
        }
        Err(e) => {
            if *e == signed_out() {
                let _ = crate::core::secrets::delete(SECRET_NS, SECRET_ACCOUNT);
            }
            c.last_error = Some(e.clone());
        }
    }
    let _ = write_connection(&c);
    out
}

pub fn mark_deleted(file: &mut Value, id: &str) {
    if !file["tombstones"].is_array() {
        file["tombstones"] = json!([]);
    }
    let synced = file["synced"].get(id).is_some();
    let list = file["tombstones"]
        .as_array_mut()
        .expect("tombstones is an array");
    if synced && !list.iter().any(|x| x.as_str() == Some(id)) {
        list.push(Value::String(id.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_rules() {
        assert_eq!(
            normalize_url(" https://bp.example.com/ ").unwrap(),
            "https://bp.example.com"
        );
        assert!(normalize_url("http://bp.example.com").is_err());
        assert!(normalize_url("http://127.0.0.1:9000").is_ok());
        assert!(normalize_url("bp.example.com").is_err());
    }

    #[test]
    fn session_cookie_is_read() {
        let mut h = reqwest::header::HeaderMap::new();
        h.append(
            reqwest::header::SET_COOKIE,
            "other=1; Path=/".parse().unwrap(),
        );
        h.append(
            reqwest::header::SET_COOKIE,
            "bp_sessao=abc123; Path=/; HttpOnly".parse().unwrap(),
        );
        assert_eq!(session_from(&h).as_deref(), Some("abc123"));
        let empty = reqwest::header::HeaderMap::new();
        assert_eq!(session_from(&empty), None);
    }

    #[test]
    fn tombstone_only_for_synced_brands() {
        let mut f = json!({"brands": [], "synced": {"a": "1"}, "tombstones": []});
        mark_deleted(&mut f, "a");
        mark_deleted(&mut f, "a");
        mark_deleted(&mut f, "never-synced");
        assert_eq!(f["tombstones"], json!(["a"]));
    }

    mod fake {
        use std::sync::{Arc, Mutex};

        use axum::extract::State;
        use axum::http::{HeaderMap, StatusCode};
        use axum::routing::{get, post};
        use axum::{Json, Router};
        use serde_json::{json, Value};

        pub type Db = Arc<Mutex<Vec<Value>>>;

        fn authed(h: &HeaderMap) -> bool {
            h.get("cookie")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|c| c.contains("bp_sessao=good"))
        }

        async fn entrar(Json(b): Json<Value>) -> (StatusCode, HeaderMap, Json<Value>) {
            let mut h = HeaderMap::new();
            if b["senha"] == "certa" {
                h.insert(
                    "set-cookie",
                    "bp_sessao=good; Path=/; HttpOnly".parse().unwrap(),
                );
                (
                    StatusCode::OK,
                    h,
                    Json(json!({"usuario": {"nome": b["usuario"]}})),
                )
            } else {
                (
                    StatusCode::UNAUTHORIZED,
                    h,
                    Json(json!({"erro": "Usuário ou senha incorretos."})),
                )
            }
        }

        async fn list(State(db): State<Db>, h: HeaderMap) -> (StatusCode, Json<Value>) {
            if !authed(&h) {
                return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Entre"})));
            }
            (StatusCode::OK, Json(json!({"marcas": *db.lock().unwrap()})))
        }

        async fn save(
            State(db): State<Db>,
            h: HeaderMap,
            Json(b): Json<Value>,
        ) -> (StatusCode, Json<Value>) {
            if !authed(&h) {
                return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Entre"})));
            }
            if h.get("origin").is_none() {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({"erro": "Origem não permitida."})),
                );
            }
            let mut d = db.lock().unwrap();
            let id = b["id"].as_str().unwrap().to_string();
            let key = format!("bkb_{id}");
            let mut dados = b["dados"].clone();
            dados["chaveMcp"] = json!(key);
            d.retain(|x| x["id"] != json!(id));
            d.push(json!({"id": id, "nome": b["nome"], "chaveMcp": key, "atualizado": "x", "dados": dados}));
            (StatusCode::OK, Json(json!({"ok": true, "chaveMcp": key})))
        }

        async fn delete(
            State(db): State<Db>,
            h: HeaderMap,
            Json(b): Json<Value>,
        ) -> (StatusCode, Json<Value>) {
            if !authed(&h) {
                return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "Entre"})));
            }
            db.lock().unwrap().retain(|x| x["id"] != b["id"]);
            (StatusCode::OK, Json(json!({"ok": true})))
        }

        pub async fn start(db: Db) -> String {
            let app = Router::new()
                .route("/api/entrar", post(entrar))
                .route(
                    "/api/branding/brandkit/marcas",
                    get(list).post(save).delete(delete),
                )
                .with_state(db);
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = l.local_addr().unwrap();
            tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
            format!("http://{addr}")
        }
    }

    #[tokio::test]
    async fn round_trip_against_fake_blueperiod() {
        use crate::core::branding::brand::upsert;
        let db: fake::Db = Default::default();
        db.lock().unwrap().push(json!({"id": "web", "chaveMcp": "bkb_web", "atualizado": "2026-01-01", "dados": {"id": "web", "nome": "Do site", "alterado": "2026-01-01T00:00:00.000Z", "visual": {"cores": {"fundo": "#ffffff"}}}}));
        let base = fake::start(db.clone()).await;

        assert!(login_at(&base, "tonho", "errada")
            .await
            .unwrap_err()
            .contains("incorretos"));
        let t = login_at(&base, "tonho", "certa").await.unwrap();
        assert_eq!(t, "good");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("brands.json");
        let mine = store::update_at(&path, |f| upsert(f, &json!({"nome": "Do app"}))).unwrap();
        let mine_id = mine["id"].as_str().unwrap().to_string();

        let r = sync_at(&path, &base, &t).await.unwrap();
        assert_eq!((r.pulled, r.pushed), (1, 1));
        let f = store::load_from(&path).unwrap().data;
        assert_eq!(f["brands"].as_array().unwrap().len(), 2);
        assert_eq!(
            f.pointer("/brands/0/chaveMcp").and_then(Value::as_str),
            Some(format!("bkb_{mine_id}").as_str())
        );
        assert_eq!(db.lock().unwrap().len(), 2);

        let again = sync_at(&path, &base, &t).await.unwrap();
        assert_eq!(
            (again.pulled, again.pushed, again.deleted_remote),
            (0, 0, 0)
        );

        store::update_at(&path, |f| {
            crate::core::branding::brand::remove(f, &mine_id);
            mark_deleted(f, &mine_id);
            Ok(())
        })
        .unwrap();
        let del = sync_at(&path, &base, &t).await.unwrap();
        assert_eq!(del.deleted_remote, 1);
        assert_eq!(db.lock().unwrap().len(), 1);
        assert_eq!(
            store::load_from(&path).unwrap().data["tombstones"],
            json!([])
        );

        db.lock().unwrap().clear();
        let gone = sync_at(&path, &base, &t).await.unwrap();
        assert_eq!(gone.dropped_local, 1);

        assert_eq!(
            sync_at(&path, &base, "bad").await.unwrap_err(),
            signed_out()
        );
    }

    // Run against a blueperiod API started on this machine: BLUEPERIOD_URL and BLUEPERIOD_USER (password "1").
    #[tokio::test]
    #[ignore]
    async fn contract_with_real_blueperiod_api() {
        use crate::core::branding::brand::upsert;
        let base = std::env::var("BLUEPERIOD_URL").unwrap();
        let user = std::env::var("BLUEPERIOD_USER").unwrap();
        assert!(login_at(&base, &user, "wrong").await.is_err());
        let t = login_at(&base, &user, "1").await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("brands.json");
        let mine = store::update_at(&path, |f| {
            upsert(
                f,
                &json!({"nome": "Feita no OmniGet", "visual": {"arroba": "@omniget"}}),
            )
        })
        .unwrap();
        let id = mine["id"].as_str().unwrap().to_string();
        let r = sync_at(&path, &base, &t).await.unwrap();
        assert_eq!(r.pushed, 1, "{r:?}");
        assert!(r.pulled >= 1, "the seeded site brand comes down: {r:?}");
        let f = store::load_from(&path).unwrap().data;
        let key = crate::core::branding::brand::find(&f, &id).unwrap()["chaveMcp"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(key.starts_with("bkb_"));

        store::update_at(&path, |f| {
            upsert(f, &json!({"id": id, "verbal": {"tagline": "Mudou no app"}}))
        })
        .unwrap();
        let r2 = sync_at(&path, &base, &t).await.unwrap();
        assert_eq!((r2.pushed, r2.pulled), (1, 0), "{r2:?}");
        let public: Value =
            reqwest::get(format!("{base}/api/branding/brandkit/publico?chave={key}"))
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
        assert_eq!(public["dados"]["verbal"]["tagline"], "Mudou no app");
        assert_eq!(public["dados"]["visual"]["arroba"], "@omniget");

        let remote = fetch_remote(&client().unwrap(), &base, &t).await.unwrap();
        let site = remote.iter().find(|m| m["nome"] == "Do site").unwrap();
        let site_id = site["id"].as_str().unwrap().to_string();
        let mut dados = site["dados"].clone();
        dados["visual"]["cores"]["destaque"] = json!("#ff0000");
        dados["alterado"] = json!(now_iso());
        push_one(&client().unwrap(), &base, &t, &dados)
            .await
            .unwrap();
        let r3 = sync_at(&path, &base, &t).await.unwrap();
        assert_eq!(r3.pulled, 1, "{r3:?}");
        let f = store::load_from(&path).unwrap().data;
        assert_eq!(
            crate::core::branding::brand::find(&f, &site_id).unwrap()["visual"]["cores"]
                ["destaque"],
            "#ff0000"
        );
        println!("CONTRACT_OK {key}");
    }
}
