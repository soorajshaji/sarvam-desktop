//! Artifact previews served from their own `artifact://` origin.
//!
//! A `srcdoc` iframe inherits the app's CSP (`script-src 'self'`), which
//! blocks the preview's inline scripts in release builds. Serving the page
//! from a separate scheme gives it its own, stricter CSP header instead. The
//! iframe is still sandboxed (`allow-scripts` only), so it gets an opaque
//! origin and cannot reach the app, its storage or the Tauri IPC.

use std::collections::VecDeque;
use std::sync::Mutex;

use tauri::http::{header, Response, StatusCode};

pub const SCHEME: &str = "artifact";
const MAX_ENTRIES: usize = 32;
const MAX_BYTES: usize = 2 * 1024 * 1024;

/// Same policy as the `<meta>` tag the UI injects: no network at all.
pub const CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
                       img-src data:; font-src data:; media-src data:; base-uri 'none'; form-action 'none'";

#[derive(Default)]
pub struct ArtifactStore {
    entries: Mutex<VecDeque<(String, String)>>,
}

impl ArtifactStore {
    /// Store a document and return its id. Keeps the most recent entries.
    pub fn put(&self, html: String) -> Result<String, String> {
        if html.len() > MAX_BYTES {
            return Err(format!("artifact is larger than {} MiB", MAX_BYTES / 1024 / 1024));
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        let mut e = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        if e.len() == MAX_ENTRIES {
            e.pop_front();
        }
        e.push_back((id.clone(), html));
        Ok(id)
    }

    pub fn get(&self, id: &str) -> Option<String> {
        let e = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        e.iter().find(|(k, _)| k == id).map(|(_, v)| v.clone())
    }

    /// Build the protocol response for a request path like `/<id>`.
    pub fn respond(&self, path: &str) -> Response<Vec<u8>> {
        let id = path.trim_start_matches('/').split(['?', '#', '/']).next().unwrap_or_default();
        let builder = Response::builder()
            .header(header::CONTENT_SECURITY_POLICY, CSP)
            .header("X-Content-Type-Options", "nosniff")
            .header(header::CACHE_CONTROL, "no-store");
        match self.get(id) {
            Some(html) => builder
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .body(html.into_bytes()),
            None => builder.status(StatusCode::NOT_FOUND).header(header::CONTENT_TYPE, "text/plain").body(b"not found".to_vec()),
        }
        .unwrap_or_else(|_| Response::new(Vec::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_stored_html_with_strict_csp() {
        let s = ArtifactStore::default();
        let id = s.put("<p>hi</p>".into()).unwrap();
        let r = s.respond(&format!("/{id}"));
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.body(), b"<p>hi</p>");
        let csp = r.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        assert!(csp.starts_with("default-src 'none'"));
        assert!(!csp.contains("connect-src") && !csp.contains("http"));
        assert_eq!(s.respond("/missing").status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn keeps_only_recent_entries_and_limits_size() {
        let s = ArtifactStore::default();
        let first = s.put("a".into()).unwrap();
        for _ in 0..MAX_ENTRIES {
            s.put("b".into()).unwrap();
        }
        assert!(s.get(&first).is_none());
        assert!(s.put("x".repeat(MAX_BYTES + 1)).is_err());
    }
}
