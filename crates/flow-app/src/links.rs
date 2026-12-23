//! Which addresses the app may open for the person.

/// The host of an `https://` address, or nothing for an address that could lead
/// somewhere other than it reads.
pub(crate) fn https_host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    if url.len() > 2000
        || url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    rest.split(['/', '?', '#']).next()
}

/// Only pages on claude.ai, such as the one that continues a conversation from
/// another device.
pub fn is_claude_link(url: &str) -> bool {
    https_host(url) == Some("claude.ai")
}

/// Only pages on github.com and gist.github.com.
pub fn is_github_link(url: &str) -> bool {
    matches!(https_host(url), Some("github.com" | "gist.github.com"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_github_pages_may_be_opened() {
        assert!(is_github_link("https://gist.github.com/someone/abc123"));
        assert!(is_github_link("https://github.com"));
        for bad in [
            "http://github.com/settings",
            "https://github.com.evil.example/x",
            "https://github.com@evil.example/x",
            "https://evil.example/https://github.com/x",
            "https://evilgithub.com/x",
            "https://github.com:8443/x",
            "https://github.com\\@evil.example/",
            "https://github.com/a b",
            "javascript:alert(1)",
            "file:///C:/Windows/System32/calc.exe",
            "",
        ] {
            assert!(!is_github_link(bad), "{bad}");
        }
    }

    #[test]
    fn only_claude_pages_may_be_opened() {
        assert!(is_claude_link("https://claude.ai/code/session_01abc"));
        assert!(is_claude_link("https://claude.ai/code?environment=x"));
        for bad in [
            "http://claude.ai/code",
            "https://claude.ai.evil.example/code",
            "https://claude.ai@evil.example/code",
            "https://evil.example/https://claude.ai/code",
            "https://evilclaude.ai/code",
            "https://claude.ai:8443/code",
            "https://claude.ai\\@evil.example/",
            "https://claude.ai/a b",
            "javascript:alert(1)",
            "",
        ] {
            assert!(!is_claude_link(bad), "{bad}");
        }
    }
}
