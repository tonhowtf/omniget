use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{catalog, client, fail};

const DEFAULT_KEY: &str = "scrapecreators_api_key";
const CUSTOM: &str = "custom_api";
const MAX_URL_LEN: usize = 500;

// WHY: the address and its key are one entry, so a key can never be read with the address of another host.
#[derive(Clone, Serialize, Deserialize)]
struct Custom {
    url: String,
    key: String,
}

/// Where Research sends its requests, with the only key that may go there.
pub struct Api {
    pub base: String,
    pub name: String,
    pub key: Option<String>,
}

fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| {
            let host = u.host_str()?.to_string();
            Some(match u.port() {
                Some(port) => format!("{host}:{port}"),
                None => host,
            })
        })
        .unwrap_or_default()
}

impl Api {
    fn scrape_creators(key: Option<String>) -> Self {
        Self {
            base: catalog::catalog().base.clone(),
            name: "ScrapeCreators".into(),
            key,
        }
    }

    fn custom(custom: Custom) -> Self {
        Self {
            name: host_of(&custom.url),
            base: custom.url,
            key: Some(custom.key),
        }
    }

    pub fn host(&self) -> String {
        host_of(&self.base)
    }
}

async fn stored<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    omniget_core::core::blocking::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())
        .and_then(|done| done)
        .map_err(|e| fail("STORE_FAILED", &e, true, "try again", Value::Null))
}

fn read_default_key() -> Result<Option<String>, String> {
    omniget_core::core::secrets::get("research", DEFAULT_KEY)
        .map(|key| key.filter(|k| !k.trim().is_empty()))
}

// WHY: an unreadable entry is an error and not "no custom URL", which would quietly go back to ScrapeCreators and spend its credits.
fn read_custom() -> Result<Option<Custom>, String> {
    omniget_core::core::secrets::get("research", CUSTOM)?
        .map(|raw| {
            serde_json::from_str(&raw)
                .map_err(|_| "the saved custom API address cannot be read".to_string())
        })
        .transpose()
}

pub async fn current() -> Result<Api, String> {
    stored(|| {
        Ok(match read_custom()? {
            Some(custom) => Api::custom(custom),
            None => Api::scrape_creators(read_default_key()?),
        })
    })
    .await
}

pub async fn status() -> Result<Value, String> {
    stored(|| {
        let custom = read_custom()?;
        let key_saved = read_default_key()?.is_some();
        Ok(json!({
            "configured": custom.is_some() || key_saved,
            "key_saved": key_saved,
            "custom_url": custom.map(|c| c.url),
        }))
    })
    .await
}

fn clean_key(key: &str, next_step: &str) -> Result<String, String> {
    let key = key.trim();
    if key.is_empty() || key.len() > 512 || key.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(fail(
            "INVALID_API_KEY",
            "the key is empty or has spaces",
            false,
            next_step,
            Value::Null,
        ));
    }
    Ok(key.to_string())
}

pub fn clean_url(raw: &str) -> Result<String, String> {
    let wrong = |message: &str| {
        fail(
            "INVALID_API_URL",
            message,
            false,
            "use an address such as https://api.example.com",
            Value::Null,
        )
    };
    let raw = raw.trim();
    if raw.len() > MAX_URL_LEN {
        return Err(wrong("the API address is too long"));
    }
    let url = url::Url::parse(raw).map_err(|_| wrong("the API address is not a valid URL"))?;
    if url.scheme() != "https" || url.host_str().is_none_or(str::is_empty) {
        return Err(wrong("the API address must start with https://"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(wrong(
            "the API address cannot have a user name or a password",
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(wrong("the API address cannot have a ? or # part"));
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}

pub fn same_origin(a: &url::Url, b: &url::Url) -> bool {
    a.scheme() == b.scheme()
        && a.host() == b.host()
        && a.port_or_known_default() == b.port_or_known_default()
}

pub async fn set_key(key: String) -> Result<(), String> {
    let key = clean_key(
        &key,
        "paste the key exactly as shown in the ScrapeCreators dashboard",
    )?;
    stored(move || omniget_core::core::secrets::set("research", DEFAULT_KEY, &key)).await
}

pub async fn clear_key() -> Result<(), String> {
    stored(|| omniget_core::core::secrets::delete("research", DEFAULT_KEY)).await
}

/// Saves the custom address with its key. Without a new key the saved one stays, only while the address is on the same host.
pub async fn set_custom(url: String, key: Option<String>) -> Result<(), String> {
    let url = clean_url(&url)?;
    let key = match key.filter(|k| !k.trim().is_empty()) {
        Some(key) => Some(clean_key(&key, "paste the key of the custom API again")?),
        None => None,
    };
    let saved = stored(move || {
        let key = key.or_else(|| {
            let saved = read_custom().ok().flatten()?;
            let same = same_origin(
                &url::Url::parse(&saved.url).ok()?,
                &url::Url::parse(&url).ok()?,
            );
            same.then_some(saved.key)
        });
        let Some(key) = key else {
            return Ok(false);
        };
        let entry = serde_json::to_string(&Custom { url, key }).map_err(|e| e.to_string())?;
        omniget_core::core::secrets::set("research", CUSTOM, &entry)?;
        Ok(true)
    })
    .await?;
    if !saved {
        return Err(fail(
            "INVALID_API_KEY",
            "a new address needs its own key",
            false,
            "paste the key of the custom API; the ScrapeCreators key is never sent to another host",
            Value::Null,
        ));
    }
    client::forget_balance();
    Ok(())
}

pub async fn clear_custom() -> Result<(), String> {
    stored(|| omniget_core::core::secrets::delete("research", CUSTOM)).await?;
    client::forget_balance();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isolated() -> (tempfile::TempDir, omniget_app_hooks::test_env::EnvGuard) {
        let dir = tempfile::tempdir().unwrap();
        let env = omniget_app_hooks::test_env::EnvGuard::acquire();
        env.set(
            omniget_core::core::secrets::SECRETS_DIR_ENV,
            dir.path().to_str(),
        );
        (dir, env)
    }

    #[test]
    fn only_a_plain_https_address_is_accepted() {
        for (given, kept) in [
            ("https://api.example.com", "https://api.example.com"),
            (" https://api.example.com/ ", "https://api.example.com"),
            (
                "https://api.example.com:8443/social/",
                "https://api.example.com:8443/social",
            ),
        ] {
            assert_eq!(clean_url(given).unwrap(), kept);
        }
        for bad in [
            "",
            "api.example.com",
            "http://api.example.com",
            "ftp://api.example.com",
            "https://",
            "https://user@api.example.com",
            "https://user:pass@api.example.com",
            "https://api.example.com?a=1",
            "https://api.example.com/#x",
        ] {
            let error = clean_url(bad).unwrap_err();
            assert!(error.starts_with("INVALID_API_URL"), "{bad}: {error}");
        }
    }

    #[tokio::test]
    async fn without_a_custom_address_the_saved_key_goes_to_scrapecreators() {
        let _isolated = isolated();
        set_key("sc-key".into()).await.unwrap();
        let api = current().await.unwrap();
        assert_eq!(api.base, "https://api.scrapecreators.com");
        assert_eq!(api.host(), "api.scrapecreators.com");
        assert_eq!(api.name, "ScrapeCreators");
        assert_eq!(api.key.as_deref(), Some("sc-key"));
        assert_eq!(status().await.unwrap()["custom_url"], Value::Null);
    }

    #[tokio::test]
    async fn a_custom_address_never_gets_the_scrapecreators_key() {
        let _isolated = isolated();
        set_key("sc-key".into()).await.unwrap();

        let refused = set_custom("https://api.example.com".into(), None)
            .await
            .unwrap_err();
        assert!(refused.starts_with("INVALID_API_KEY"));
        assert_eq!(
            current().await.unwrap().base,
            "https://api.scrapecreators.com"
        );

        set_custom("https://api.example.com/".into(), Some("own-key".into()))
            .await
            .unwrap();
        let api = current().await.unwrap();
        assert_eq!(api.base, "https://api.example.com");
        assert_eq!(api.name, "api.example.com");
        assert_eq!(api.key.as_deref(), Some("own-key"));
        let shown = status().await.unwrap();
        assert_eq!(shown["key_saved"], true);
        assert_eq!(shown["custom_url"], "https://api.example.com");
        assert!(!shown.to_string().contains("own-key"));

        clear_custom().await.unwrap();
        let api = current().await.unwrap();
        assert_eq!(api.base, "https://api.scrapecreators.com");
        assert_eq!(api.key.as_deref(), Some("sc-key"));
    }

    #[tokio::test]
    async fn the_custom_key_stays_on_its_host_when_the_address_changes() {
        let _isolated = isolated();
        set_custom("https://api.example.com".into(), Some("own-key".into()))
            .await
            .unwrap();
        set_custom("https://api.example.com/social".into(), Some(" ".into()))
            .await
            .unwrap();
        let api = current().await.unwrap();
        assert_eq!(api.base, "https://api.example.com/social");
        assert_eq!(api.key.as_deref(), Some("own-key"));

        for other in ["https://other.example.com", "https://api.example.com:8443"] {
            let error = set_custom(other.into(), None).await.unwrap_err();
            assert!(error.starts_with("INVALID_API_KEY"), "{other}");
        }
        assert_eq!(
            current().await.unwrap().base,
            "https://api.example.com/social"
        );
    }

    #[tokio::test]
    async fn a_damaged_custom_address_does_not_fall_back_to_scrapecreators() {
        let _isolated = isolated();
        set_key("sc-key".into()).await.unwrap();
        omniget_core::core::secrets::set("research", CUSTOM, "{").unwrap();
        let error = current().await.err().unwrap();
        assert!(error.starts_with("STORE_FAILED"));
        clear_custom().await.unwrap();
        assert!(current().await.is_ok());
    }
}
