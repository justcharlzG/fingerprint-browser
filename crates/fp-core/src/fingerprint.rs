use crate::models::Environment;
use rand::Rng;

/// (country code, IANA timezone, language)
pub const COUNTRY_PRESETS: &[(&str, &str, &str)] = &[
    ("US", "America/New_York", "en-US"),
    ("JP", "Asia/Tokyo", "ja-JP"),
    ("HK", "Asia/Hong_Kong", "zh-HK"),
    ("SG", "Asia/Singapore", "en-SG"),
    ("GB", "Europe/London", "en-GB"),
    ("DE", "Europe/Berlin", "de-DE"),
    ("TW", "Asia/Taipei", "zh-TW"),
    ("KR", "Asia/Seoul", "ko-KR"),
    ("CN", "Asia/Shanghai", "zh-CN"),
    ("AU", "Australia/Sydney", "en-AU"),
    ("CA", "America/Toronto", "en-CA"),
    ("FR", "Europe/Paris", "fr-FR"),
    ("NL", "Europe/Amsterdam", "nl-NL"),
    ("IN", "Asia/Kolkata", "en-IN"),
];

pub fn country_preset(code: &str) -> Option<(&'static str, &'static str)> {
    COUNTRY_PRESETS
        .iter()
        .find(|(c, _, _)| c.eq_ignore_ascii_case(code))
        .map(|(_, tz, lang)| (*tz, *lang))
}

/// Common Mac logical resolutions.
pub const SCREEN_SPECS: &[(i64, i64)] = &[
    (1440, 900),
    (1512, 982),
    (1728, 1117),
    (1280, 800),
    (1680, 1050),
    (1920, 1080),
    (2560, 1440),
    (1366, 768),
];

pub fn random_seed() -> i64 {
    rand::thread_rng().gen_range(100_000..2_000_000_000)
}

pub fn screen_for_seed(seed: i64) -> (i64, i64) {
    let idx = (seed.unsigned_abs() as usize) % SCREEN_SPECS.len();
    SCREEN_SPECS[idx]
}

#[derive(Debug, Clone)]
pub struct ProxyEndpoint {
    /// "http" for the local bridge, "socks5" for sing-box.
    pub scheme: String,
    pub port: u16,
}

#[derive(Debug, Clone, Copy)]
pub struct WindowPlacement {
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
}

const MANAGED_PREFIXES: &[&str] = &[
    "--user-data-dir",
    "--proxy-server",
    "--remote-debugging-port",
    "--remote-debugging-address",
];

const FINGERPRINT_PREFIXES: &[&str] = &[
    "--fingerprint",
    "--fingerprint-platform",
    "--fingerprint-brand",
    "--fingerprint-screen-width",
    "--fingerprint-screen-height",
    "--timezone",
    "--lang",
    "--use-mock-keychain",
];

fn arg_matches(arg: &str, prefix: &str) -> bool {
    arg == prefix || arg.starts_with(&format!("{prefix}="))
}

/// Pure launch-args builder (DESIGN §4 recipe).
/// Managed args win over user customArgs; chrome environments get no
/// fingerprint args and no --use-mock-keychain.
pub fn build_launch_args(
    env: &Environment,
    proxy: Option<&ProxyEndpoint>,
    debug_port: Option<u16>,
    window: Option<WindowPlacement>,
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let is_fp = env.kind == "fingerprint";

    if is_fp {
        if let Some(seed) = env.seed {
            args.push(format!("--fingerprint={seed}"));
        }
        args.push("--fingerprint-platform=macos".to_string());
        args.push("--fingerprint-brand=Chrome".to_string());
        if let Some(tz) = &env.timezone {
            args.push(format!("--timezone={tz}"));
        }
        if let Some(lang) = &env.language {
            args.push(format!("--lang={lang}"));
        }
        if let Some(w) = env.screen_width {
            args.push(format!("--fingerprint-screen-width={w}"));
        }
        if let Some(h) = env.screen_height {
            args.push(format!("--fingerprint-screen-height={h}"));
        }
        args.push("--use-mock-keychain".to_string());
    }

    args.push(format!("--user-data-dir={}", env.user_data_dir));
    if let Some(p) = proxy {
        args.push(format!(
            "--proxy-server={}://127.0.0.1:{}",
            p.scheme, p.port
        ));
    }
    if let Some(port) = debug_port {
        args.push(format!("--remote-debugging-port={port}"));
        args.push("--remote-debugging-address=127.0.0.1".to_string());
    }
    if let Some(w) = window {
        args.push(format!("--window-size={},{}", w.width, w.height));
        args.push(format!("--window-position={},{}", w.x, w.y));
    }
    args.push("--no-first-run".to_string());
    args.push("--no-default-browser-check".to_string());

    for arg in &env.custom_args {
        let a = arg.trim();
        if a.is_empty() {
            continue;
        }
        if MANAGED_PREFIXES.iter().any(|p| arg_matches(a, p)) {
            continue;
        }
        if window.is_some()
            && (arg_matches(a, "--window-size") || arg_matches(a, "--window-position"))
        {
            continue;
        }
        if is_fp && FINGERPRINT_PREFIXES.iter().any(|p| arg_matches(a, p)) {
            continue;
        }
        if !is_fp && FINGERPRINT_PREFIXES.iter().any(|p| arg_matches(a, p)) {
            // Never inject fingerprint/mock-keychain args into a real Chrome
            // profile: mock keychain would break cookie decryption.
            continue;
        }
        args.push(a.to_string());
    }

    if let Some(url) = &env.startup_url {
        if !url.trim().is_empty() {
            args.push(url.clone());
        }
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(kind: &str) -> Environment {
        Environment {
            id: "e1".into(),
            name: "t".into(),
            group_name: "".into(),
            note: "".into(),
            kind: kind.into(),
            browser_app_id: "a1".into(),
            user_data_dir: "/tmp/profile".into(),
            custom_args: vec![
                "--user-data-dir=/evil".into(),
                "--proxy-server=http://evil:1".into(),
                "--remote-debugging-port=9999".into(),
                "--disable-gpu".into(),
            ],
            startup_url: Some("https://example.com".into()),
            proxy_node_id: None,
            seed: Some(1111),
            screen_width: Some(1512),
            screen_height: Some(982),
            timezone: Some("Asia/Tokyo".into()),
            language: Some("ja-JP".into()),
            exit_country: Some("JP".into()),
            created_at: 0,
            last_launched_at: None,
            running: false,
            dock_icon: None,
            dock_label: None,
            dock_pinned: false,
        }
    }

    #[test]
    fn fingerprint_args_recipe() {
        let proxy = ProxyEndpoint {
            scheme: "http".into(),
            port: 18080,
        };
        let args = build_launch_args(&env("fingerprint"), Some(&proxy), None, None);
        assert!(args.contains(&"--fingerprint=1111".to_string()));
        assert!(args.contains(&"--fingerprint-platform=macos".to_string()));
        assert!(args.contains(&"--fingerprint-brand=Chrome".to_string()));
        assert!(args.contains(&"--timezone=Asia/Tokyo".to_string()));
        assert!(args.contains(&"--lang=ja-JP".to_string()));
        assert!(args.contains(&"--fingerprint-screen-width=1512".to_string()));
        assert!(args.contains(&"--use-mock-keychain".to_string()));
        assert!(args.contains(&"--user-data-dir=/tmp/profile".to_string()));
        assert!(args.contains(&"--proxy-server=http://127.0.0.1:18080".to_string()));
        assert!(args.contains(&"--disable-gpu".to_string()));
        assert!(!args.iter().any(|a| a.contains("evil")));
        assert!(!args.iter().any(|a| a.contains("9999")));
        assert_eq!(args.last().unwrap(), "https://example.com");
    }

    #[test]
    fn chrome_args_no_fingerprint_no_mock_keychain() {
        let mut e = env("chrome");
        e.custom_args.push("--use-mock-keychain".into());
        e.custom_args.push("--fingerprint=42".into());
        let args = build_launch_args(&e, None, Some(9222), None);
        assert!(!args.iter().any(|a| a.starts_with("--fingerprint")));
        assert!(!args.iter().any(|a| a == "--use-mock-keychain"));
        assert!(args.contains(&"--remote-debugging-port=9222".to_string()));
        assert!(args.contains(&"--remote-debugging-address=127.0.0.1".to_string()));
    }

    #[test]
    fn presets_cover_required_countries() {
        for c in ["US", "JP", "HK", "SG", "GB", "DE", "TW", "KR"] {
            let (tz, lang) = country_preset(c).unwrap_or_else(|| panic!("missing {c}"));
            assert!(!tz.is_empty() && !lang.is_empty());
        }
        assert_eq!(country_preset("jp"), Some(("Asia/Tokyo", "ja-JP")));
    }

    #[test]
    fn screen_pick_is_stable() {
        assert_eq!(screen_for_seed(1111), screen_for_seed(1111));
        assert!(SCREEN_SPECS.contains(&screen_for_seed(2222)));
    }
}
