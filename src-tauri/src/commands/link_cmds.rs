//! Opening web links (About box, NDI download page) in the system browser.
//!
//! Replaces tauri-plugin-opener, which was used for nothing else and pulled
//! in unmaintained D-Bus crates. Only `http`/`https` URLs are accepted, so the
//! webview can't use this to launch local files or other URL schemes.

/// `true` for a well-formed `http://` or `https://` URL with a host and no
/// whitespace or control characters.
pub fn is_web_url(url: &str) -> bool {
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty()
        && !host.starts_with('-')
        && url.len() <= 2048
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Open `url` in the default browser.
#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    if !is_web_url(&url) {
        return Err(format!("not a web link: {url}"));
    }
    open::that_detached(&url).map_err(|e| format!("couldn't open {url}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_web_links_are_opened() {
        assert!(is_web_url(
            "https://github.com/allaccessstudio/cued/releases"
        ));
        assert!(is_web_url("http://ndi.video/tools"));
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "smb://server/share",
            "https://",
            "https:///path",
            "https://-oProxyCommand=x",
            "https://example.com/a b",
            "https://example.com/\n",
            "/usr/bin/calc",
            "",
        ] {
            assert!(!is_web_url(bad), "{bad:?} must be refused");
        }
    }
}
