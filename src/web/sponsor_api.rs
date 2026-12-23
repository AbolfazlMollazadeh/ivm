//! Sponsor slot (S-section 24): an optional, operator-configured card.
//! No third-party script, no tracking: the logo is an uploaded raster image
//! stored locally and served from this origin; the link opens in a new tab
//! with `noopener noreferrer nofollow sponsored`.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::api::{AppState, err};

pub const SETTING: &str = "sponsor";
/// The built-in INMAPP banner switch. Absent = default: on for a fresh
/// install; off when the operator had already saved sponsorship as off
/// (an explicit opt-out from an earlier version is respected).
pub const INMAPP: &str = "inmapp_banner";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Inmapp {
    pub enabled: bool,
}

pub fn inmapp_enabled(c: &rusqlite::Connection) -> rusqlite::Result<bool> {
    if let Some(i) = crate::settings::get::<Inmapp>(c, INMAPP)? {
        return Ok(i.enabled);
    }
    Ok(crate::settings::get::<Sponsor>(c, SETTING)?.is_none_or(|s| s.enabled))
}
const MAX_LOGO_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Sponsor {
    pub enabled: bool,
    pub name: String,
    pub description: String,
    pub url: String,
    /// Base64 of a PNG, JPEG or WebP image (never SVG: no active content).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
}

fn image_type(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

impl Sponsor {
    pub fn validate(&self) -> Result<(), String> {
        let printable = |s: &str| !s.chars().any(char::is_control);
        if self.name.chars().count() > 48 || !printable(&self.name) {
            return Err("name: up to 48 printable characters".into());
        }
        if self.description.chars().count() > 160 || !printable(&self.description) {
            return Err("description: up to 160 printable characters".into());
        }
        if self.enabled && self.name.trim().is_empty() {
            return Err("a visible sponsor needs a name".into());
        }
        if !self.url.is_empty() {
            let rest = self
                .url
                .strip_prefix("https://")
                .ok_or("link: only https:// addresses")?;
            let host = rest.split(['/', '?', '#']).next().unwrap_or("");
            if host.is_empty()
                || host.contains('@')
                || self.url.len() > 300
                || !printable(&self.url)
            {
                return Err("link: a plain https:// address without credentials".into());
            }
        }
        if let Some(l) = &self.logo {
            let raw = base64::engine::general_purpose::STANDARD
                .decode(l)
                .map_err(|_| "logo: invalid encoding")?;
            if raw.len() > MAX_LOGO_BYTES {
                return Err(format!("logo: at most {} KiB", MAX_LOGO_BYTES / 1024));
            }
            image_type(&raw).ok_or("logo: PNG, JPEG or WebP only")?;
        }
        Ok(())
    }
}

async fn load(st: &AppState) -> Option<Sponsor> {
    st.with_db(|db| crate::settings::get::<Sponsor>(db.connection(), SETTING))
        .await
        .and_then(Result::ok)
        .map(Option::unwrap_or_default)
}

#[derive(Deserialize)]
pub struct InmappIn {
    enabled: bool,
}

pub async fn set_inmapp(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let Ok(i) = serde_json::from_slice::<InmappIn>(&body) else {
        return err(StatusCode::BAD_REQUEST, "invalid");
    };
    let v = Inmapp { enabled: i.enabled };
    match st
        .with_db(move |db| crate::settings::put(db.connection(), INMAPP, &v))
        .await
    {
        Some(Ok(())) => Json(json!({ "ok": true, "inmapp": i.enabled })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn get(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let Some(s) = load(&st).await else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    let Some(Ok(inmapp)) = st.with_db(|db| inmapp_enabled(db.connection())).await else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    Json(json!({
        "inmapp": inmapp,
        "enabled": s.enabled,
        "name": s.name,
        "description": s.description,
        "url": s.url,
        "has_logo": s.logo.is_some(),
        "contact": "https://t.me/aqabolbol",
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct SponsorIn {
    enabled: bool,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    url: String,
    /// None = keep the current logo; "" = remove; base64 = replace.
    #[serde(default)]
    logo: Option<String>,
}

pub async fn set(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let i: SponsorIn = match serde_json::from_slice(&body) {
        Ok(i) => i,
        Err(_) => return err(StatusCode::BAD_REQUEST, "invalid"),
    };
    let Some(cur) = load(&st).await else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    let s = Sponsor {
        enabled: i.enabled,
        name: i.name.trim().to_string(),
        description: i.description.trim().to_string(),
        url: i.url.trim().to_string(),
        logo: match i.logo {
            None => cur.logo,
            Some(l) if l.is_empty() => None,
            Some(l) => Some(l),
        },
    };
    if let Err(m) = s.validate() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid", "message": m })),
        )
            .into_response();
    }
    match st
        .with_db(move |db| crate::settings::put(db.connection(), SETTING, &s))
        .await
    {
        Some(Ok(())) => Json(json!({ "ok": true })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn logo(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let raw = load(&st)
        .await
        .and_then(|s| s.logo)
        .and_then(|l| base64::engine::general_purpose::STANDARD.decode(l).ok());
    let Some((raw, ty)) = raw.and_then(|r| image_type(&r).map(|t| (r, t))) else {
        return err(StatusCode::NOT_FOUND, "not_found");
    };
    let mut r = raw.into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(ty));
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=300"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png() -> String {
        base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\n0000")
    }

    #[test]
    fn inmapp_default_on_fresh_and_respects_saved_opt_out() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::storage::Db::open(
            &dir.path().join("s.db"),
            crate::storage::OpenMode::ReadWriteMigrate,
        )
        .unwrap();
        let c = db.connection();
        assert!(inmapp_enabled(c).unwrap(), "fresh install: on");
        crate::settings::put(c, SETTING, &Sponsor::default()).unwrap();
        assert!(!inmapp_enabled(c).unwrap(), "saved sponsorship off: off");
        crate::settings::put(c, INMAPP, &Inmapp { enabled: true }).unwrap();
        assert!(inmapp_enabled(c).unwrap(), "explicit switch wins");
    }

    #[test]
    fn validation() {
        let ok = Sponsor {
            enabled: true,
            name: "Example Host".into(),
            description: "Servers in two regions".into(),
            url: "https://example.com/ivm".into(),
            logo: Some(png()),
        };
        assert!(ok.validate().is_ok());
        for bad in [
            Sponsor {
                url: "http://example.com".into(),
                ..ok.clone()
            },
            Sponsor {
                url: "javascript:alert(1)".into(),
                ..ok.clone()
            },
            Sponsor {
                url: "https://u:p@example.com".into(),
                ..ok.clone()
            },
            Sponsor {
                name: String::new(),
                ..ok.clone()
            },
            Sponsor {
                name: "a\u{7}".into(),
                ..ok.clone()
            },
            Sponsor {
                logo: Some(base64::engine::general_purpose::STANDARD.encode(b"<svg onload=x>")),
                ..ok.clone()
            },
            Sponsor {
                logo: Some(base64::engine::general_purpose::STANDARD.encode(vec![0x89; 70_000])),
                ..ok.clone()
            },
        ] {
            assert!(bad.validate().is_err(), "{bad:?}");
        }
        assert!(Sponsor::default().validate().is_ok(), "disabled and empty");
    }
}
