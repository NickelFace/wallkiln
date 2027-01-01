// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! address.rs — a wallpaper that is a page on the internet.
//!
//! Its folder in the library holds the address (`wallkiln_address` in
//! project.json) and a short page of its own. The address alone does nothing:
//! it is loaded only after the user has said so for that folder and that
//! address, which is written in `urls.json` among the settings. So a folder or
//! ZIP that somebody else made cannot bring a network wallpaper in unasked.
//!
//! The page itself is shown as any page of the internet is: it has no access to
//! the files of the computer, and WallKiln tells it only the sound spectrum.

use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The key of project.json that names the address.
const KEY: &str = "wallkiln_address";
const LONGEST: usize = 2048;

/// The address as it will be kept: `http` or `https`, and no name or password
/// in it. Without a scheme it is taken as `https`.
pub fn parse(text: &str) -> Option<String> {
    let text = text.trim();
    let odd = |c: char| c.is_whitespace() || c.is_control() || "<>\"\\`{}|^".contains(c);
    if text.is_empty() || text.len() > LONGEST || text.chars().any(odd) {
        return None;
    }
    let (scheme, rest) = match text.split_once("://") {
        Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
        None => {
            // `javascript:…`, `file:…` and `data:…` have a colon that is not followed by a port.
            let head = text.split(['/', '?', '#']).next().unwrap_or_default();
            let port = head.rsplit_once(':').map(|(_, port)| port);
            if port.is_some_and(|p| !head.ends_with(']') && (p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))) {
                return None;
            }
            ("https".to_owned(), text)
        }
    };
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if !good_authority(authority) {
        return None;
    }
    Some(format!("{scheme}://{}{tail}", authority.to_ascii_lowercase()))
}

/// A host, and perhaps a port. `user@host` is refused: a password would be kept
/// as plain text, and such addresses mostly pretend to be another site.
fn good_authority(authority: &str) -> bool {
    let (host, port) = match authority.strip_prefix('[') {
        Some(rest) => {
            let Some((v6, after)) = rest.split_once(']') else { return false };
            if v6.is_empty() || !v6.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.') {
                return false;
            }
            ("v6", if after.is_empty() { None } else { Some(after.strip_prefix(':').unwrap_or("x")) })
        }
        None => match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        },
    };
    let named =
        !host.is_empty() && host.chars().all(|c| c.is_alphanumeric() || "-._".contains(c)) && host.chars().any(char::is_alphanumeric);
    named && port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n > 0))
}

/// The host of an address, with its port.
pub fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or_default()
}

/// Whether a page at `address` may go to `to` by itself: the same site, with or
/// without `www`, or a name under it.
#[cfg(any(windows, test))]
pub fn same_site(to: &str, address: &str) -> bool {
    let Some(to) = parse(to).filter(|_| to.contains("://")) else { return false };
    let bare = |a: &str| host(a).trim_start_matches("www.").to_owned();
    let (to, home) = (bare(&to), bare(address));
    to == home || to.ends_with(&format!(".{home}"))
}

/// Percent-encoded, to travel behind the `#` of another address.
#[cfg(any(target_os = "linux", test))]
pub fn encode(address: &str) -> String {
    let mut out = String::new();
    for b in address.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The address the wallpaper in `folder` loads, if it is one of these.
pub fn of(folder: &Path) -> Option<String> {
    let project = crate::library::read_project(folder).ok()?;
    let written = project[KEY].as_str()?;
    parse(written).filter(|a| a == written)
}

/// Whether the user has let the wallpaper in `folder` load `address`.
pub fn allowed(folder: &Path, address: &str) -> bool {
    allowed_in(&list_path(), folder, address)
}

/// Let it load that, from now on.
pub fn allow(folder: &Path, address: &str) -> Result<()> {
    allow_in(&list_path(), folder, Some(address))
}

/// It is gone: another that comes under its name is asked about again.
pub fn forget(folder: &Path) {
    let path = list_path();
    if path.is_file() {
        if let Err(e) = allow_in(&path, folder, None) {
            log::warn!("the addresses cannot be written: {e:#}");
        }
    }
}

/// The address the copy of a page (`web::prepare`) is to load: the one in it,
/// when the user has agreed to that address for some wallpaper. The wallpaper
/// itself was asked about before the copy was made.
pub fn shown_by(copy: &Path) -> Option<String> {
    let address = of(copy)?;
    list_in(&list_path()).values().any(|a| *a == address).then_some(address)
}

/// A wallpaper of `address` in the library `root`, allowed to load it: the user
/// has just agreed to that. The same address gives the same folder.
pub fn add(address: &str, root: &Path) -> Result<PathBuf> {
    let folder = create(address, root)?;
    allow(&folder, address)?;
    Ok(folder)
}

fn create(address: &str, root: &Path) -> Result<PathBuf> {
    let address = parse(address).context("only http and https addresses can be wallpapers")?;
    let title = host(&address).trim_start_matches("www.").to_owned();
    let name: String = title.chars().map(|c| if c.is_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    let name = name.trim_matches(['.', '_']).chars().take(60).collect::<String>();
    crate::library::write_wallpaper(root, None, &name, &address, |part| {
        let project = serde_json::json!({
            "title": title, "type": "web", "file": "index.html", "source": address, KEY: address,
        });
        std::fs::write(part.join("project.json"), serde_json::to_string_pretty(&project)?)?;
        std::fs::write(part.join("index.html"), stand_page(&address))?;
        Ok(())
    })
}

/// What is seen instead of the address where WallKiln's plugin does not know of
/// such wallpapers yet: Plasma keeps an older one until it restarts.
fn stand_page(address: &str) -> String {
    let text = address.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        "<!DOCTYPE html>\n<meta charset=\"utf-8\">\n<body style=\"margin:0;height:100vh;display:flex;flex-direction:column;\
         align-items:center;justify-content:center;background:#1c1e2c;color:#9a9db3;font:18px sans-serif\">\n\
         <p>{text}</p>\n<p>WallKiln shows this page from the internet. Restart Plasma once if you can read this on the desktop.</p>\n"
    )
}

fn list_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("wallkiln/urls.json")
}

/// A folder as the list names it: one spelling for one folder.
fn key(folder: &Path) -> String {
    let real = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    #[cfg(windows)]
    let real = crate::plasma::plain(&real);
    real.to_string_lossy().into_owned()
}

fn list_in(list: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(list).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn allowed_in(list: &Path, folder: &Path, address: &str) -> bool {
    let key = key(folder);
    list_in(list).iter().any(|(f, a)| a == address && if cfg!(windows) { f.to_lowercase() == key.to_lowercase() } else { *f == key })
}

fn allow_in(list: &Path, folder: &Path, address: Option<&str>) -> Result<()> {
    let mut all = list_in(list);
    let key = key(folder);
    match address {
        Some(address) => all.insert(key, address.to_owned()),
        None => all.remove(&key),
    };
    if let Some(dir) = list.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(list, serde_json::to_string_pretty(&all)?).with_context(|| format!("writing {}", list.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_are_taken() {
        assert_eq!(parse(" Example.COM ").as_deref(), Some("https://example.com"));
        assert_eq!(parse("HTTP://Example.com:8080/A?b=1#C").as_deref(), Some("http://example.com:8080/A?b=1#C"));
        assert_eq!(parse("localhost:3000/clock").as_deref(), Some("https://localhost:3000/clock"));
        assert_eq!(parse("https://[::1]:8000/").as_deref(), Some("https://[::1]:8000/"));
        assert_eq!(parse("https://пример.рф/").as_deref(), Some("https://пример.рф/"));
        for bad in [
            "",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<p>",
            "data:,x",
            "ftp://example.com",
            "chrome://settings",
            "https://",
            "https://user:pass@example.com",
            "https://bank.example@evil.example",
            "https://exa mple.com",
            "https://example.com/\"><script>",
            "https://example.com:0",
            "https://example.com:99999",
            "https://..",
            "/etc/passwd",
            "//example.com",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(parse(&format!("https://example.com/{}", "a".repeat(LONGEST))), None);
    }

    #[test]
    fn a_page_stays_on_its_site() {
        let home = "https://www.example.com/clock";
        for to in ["https://example.com/", "http://www.example.com/x", "https://app.example.com"] {
            assert!(same_site(to, home), "{to}");
        }
        for to in ["https://example.org/", "https://badexample.com", "https://example.com.evil.net", "file:///etc/passwd", "example.com"] {
            assert!(!same_site(to, home), "{to}");
        }
        assert_eq!(encode("https://a.b/c d#é"), "https%3A%2F%2Fa.b%2Fc%20d%23%C3%A9");
    }

    #[test]
    fn an_address_wallpaper_is_loaded_only_after_the_user_said_so() {
        let tmp = std::env::temp_dir().join(format!("wallkiln-address-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let (root, list) = (tmp.join("library"), tmp.join("urls.json"));
        let address = "https://www.example.com/x?a=1&b='2'";
        let folder = create(address, &root).unwrap();
        assert_eq!(folder, root.join("example.com"));
        assert_eq!(of(&folder).as_deref(), Some(address));
        assert!(!allowed_in(&list, &folder, address), "a folder from elsewhere is not enough");
        allow_in(&list, &folder, Some(address)).unwrap();
        assert!(allowed_in(&list, &folder, address));
        assert!(!allowed_in(&list, &folder, "https://evil.example"), "nor another address in the same folder");
        // The page of its own loads nothing, so it is not marked as one that needs the internet.
        assert!(crate::support::page_gaps(&folder).is_empty());
        let page = std::fs::read_to_string(folder.join("index.html")).unwrap();
        assert!(page.contains("a=1&amp;b='2'"), "{page}");
        // The same address again, and another of the same host.
        assert_eq!(create(address, &root).unwrap(), folder);
        let other = create("https://example.com/y", &root).unwrap();
        assert_ne!(other, folder);
        assert!(!crate::storage::same_wallpaper(&folder, &other), "two addresses are two wallpapers");
        allow_in(&list, &folder, None).unwrap();
        assert!(!allowed_in(&list, &folder, address));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_written_address_must_be_a_web_one() {
        let tmp = std::env::temp_dir().join(format!("wallkiln-address-bad-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        for (written, good) in [("file:///etc/passwd", false), ("example.com", false), ("https://example.com", true)] {
            std::fs::write(tmp.join("project.json"), serde_json::json!({"type": "web", KEY: written}).to_string()).unwrap();
            assert_eq!(of(&tmp).is_some(), good, "{written}");
        }
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
