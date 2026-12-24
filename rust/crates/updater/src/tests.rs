use super::*;

/// SHA-256 of `abc`.
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const URL: &str = "https://github.com/B1progame/ccrosshair/releases/download/v2.1.0/CrosshairOverlay-Setup-2.1.0.exe";

fn release(assets: &str) -> String {
    format!(r#"{{"tag_name":"v2.1.0","body":" notes ","assets":[{assets}]}}"#)
}

fn asset(name: &str, url: &str, size: u64, digest: &str) -> String {
    format!(r#"{{"name":"{name}","browser_download_url":"{url}","size":{size},"digest":{digest}}}"#)
}

fn good() -> String {
    let digest = format!("\"sha256:{ABC}\"");
    asset("CrosshairOverlay-Setup-2.1.0.exe", URL, 3, &digest)
}

#[test]
fn version_comparison() {
    for (latest, current) in [
        ("2.0.1", "2.0.0"),
        ("2.10.0", "2.9.9"),
        ("3", "v2.9"),
        ("2.0.0", "2.0.0-beta.1"),
    ] {
        assert!(is_newer(latest, current).unwrap(), "{latest} > {current}");
    }
    for (latest, current) in [("2.0", "2.0.0"), ("1.9.0", "2.0.0"), ("2.0.0", "2.0.0+7")] {
        assert!(!is_newer(latest, current).unwrap(), "{latest} <= {current}");
    }
    for bad in ["", "1..2", "1.2-rc1", "../1", "+1", "latest"] {
        assert!(is_newer(bad, "1.0.0").is_err(), "{bad}");
    }
}

#[test]
fn picks_only_the_exact_asset() {
    let digest = format!("\"sha256:{ABC}\"");
    let decoys = [
        "CrosshairOverlay-Setup-2.0.0.exe",
        "CrosshairOverlay-Setup-2.1.0-evil.exe",
        "crosshairoverlay-setup-2.1.0.exe",
    ]
    .map(|n| asset(n, "https://github.com/x", 3, &digest));
    let json = release(&format!("{},{}", decoys.join(","), good()));
    let update = parse_release(json.as_bytes(), "2.0.0").unwrap().unwrap();
    assert_eq!(update.url, URL);
    assert_eq!((update.version.as_str(), update.size), ("2.1.0", 3));
    assert_eq!(
        (update.notes.as_str(), update.sha256.as_str()),
        ("notes", ABC)
    );

    let json = release(&decoys.join(","));
    assert!(parse_release(json.as_bytes(), "2.0.0").is_err());
    assert!(parse_release(json.as_bytes(), "2.1.0").unwrap().is_none());
}

#[test]
fn rejects_bad_asset_metadata() {
    let name = "CrosshairOverlay-Setup-2.1.0.exe";
    let ok = format!("\"sha256:{ABC}\"");
    for bad in [
        asset(name, URL, 3, "null"),
        asset(name, URL, 3, "\"sha256:1234\""),
        asset(name, URL, 3, &format!("\"md5:{ABC}\"")),
        asset(name, URL, 0, &ok),
        asset(name, URL, MAX_SIZE + 1, &ok),
        asset(name, "https://evil.example/x.exe", 3, &ok),
    ] {
        assert!(
            parse_release(release(&bad).as_bytes(), "2.0.0").is_err(),
            "{bad}"
        );
    }
}

#[test]
fn host_allow_list() {
    for url in [
        "https://github.com/a",
        "https://objects.githubusercontent.com/a?x=1",
        "https://release-assets.githubusercontent.com/a",
    ] {
        assert!(check_url(url, DOWNLOAD_HOSTS).is_ok(), "{url}");
    }
    for url in [
        "http://github.com/a",
        "https://github.com.evil.example/a",
        "https://evil.example/github.com",
        "https://github.com@evil.example/a",
        "https://evil.example@github.com/a",
        "https://github.com:8443/a",
        "https://raw.githubusercontent.com/a",
        "https://api.github.com/a",
        "//github.com/a",
        "/relative",
    ] {
        assert!(check_url(url, DOWNLOAD_HOSTS).is_err(), "{url}");
    }
}

#[test]
fn accepts_matching_hash() {
    let mut seen = (0, 0);
    let path = save_verified(&b"abc"[..], "x.exe", 3, ABC, &mut |d, t| seen = (d, t)).unwrap();
    assert_eq!(seen, (3, 3));
    assert_eq!(fs::read(&path).unwrap(), b"abc");
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn rejects_wrong_hash_or_length() {
    for (data, size) in [(&b"abd"[..], 3), (b"ab", 3), (b"abcd", 3)] {
        let result = save_verified(data, "x.exe", size, ABC, &mut |_, _| {});
        assert!(matches!(result, Err(Error::Integrity(_))), "{data:?}");
    }
}

#[test]
#[ignore = "uses the network: cargo test -- --ignored --nocapture"]
fn live_check() {
    let result = check("0.0.0").expect("check failed");
    match result {
        Some(u) => println!(
            "version={} size={} sha256={} url={}",
            u.version, u.size, u.sha256, u.url
        ),
        None => println!("no update"),
    }
}
