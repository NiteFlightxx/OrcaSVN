use semver::Version;
use serde::Deserialize;

const RELEASES_PAGE: &str = "https://github.com/NiteFlightxx/OrcaSVN/releases";
const RELEASE_TAG_PREFIX: &str = "https://github.com/NiteFlightxx/OrcaSVN/releases/tag/v";

#[derive(Deserialize)]
struct Feed {
    #[serde(rename = "entry", default)]
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "link", default)]
    links: Vec<Link>,
}

#[derive(Deserialize)]
struct Link {
    #[serde(rename = "@href")]
    href: String,
}

fn installer_from_feed(feed: &str, current: &Version) -> Result<Option<String>, String> {
    let feed: Feed = quick_xml::de::from_str(feed).map_err(|error| error.to_string())?;
    let newest = feed
        .entries
        .into_iter()
        .flat_map(|entry| entry.links)
        .filter_map(|link| Version::parse(link.href.strip_prefix(RELEASE_TAG_PREFIX)?).ok())
        .max()
        .ok_or_else(|| "The release feed did not contain any ForkSVN versions".to_string())?;

    Ok((newest > *current)
        .then(|| format!("{RELEASES_PAGE}/download/v{newest}/ForkSVN_{newest}_x64-setup.exe")))
}

#[tauri::command]
pub async fn latest_windows_installer() -> Result<Option<String>, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("ForkSVN/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| error.to_string())?;
    let response = client
        .get(format!("{RELEASES_PAGE}.atom"))
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("GitHub returned HTTP {}", response.status()));
    }
    let feed = response.text().await.map_err(|error| error.to_string())?;
    let current = Version::parse(env!("CARGO_PKG_VERSION")).map_err(|error| error.to_string())?;
    let Some(installer) = installer_from_feed(&feed, &current)? else {
        return Ok(None);
    };

    let response = client
        .head(&installer)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() && !response.status().is_redirection() {
        return Err(format!(
            "Installer download returned HTTP {}",
            response.status()
        ));
    }
    Ok(Some(installer))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<feed xmlns="http://www.w3.org/2005/Atom">
      <link href="https://github.com/NiteFlightxx/OrcaSVN/releases"/>
      <entry><link href="https://github.com/NiteFlightxx/OrcaSVN/releases/tag/v0.6.5-rc.9"/></entry>
      <entry><link href="https://github.com/NiteFlightxx/OrcaSVN/releases/tag/v0.6.5-rc.11"/></entry>
      <entry><link href="https://github.com/NiteFlightxx/OrcaSVN/releases/tag/v0.6.5-rc.10"/></entry>
      <entry><link href="https://github.com/wustites/OrcaSVN/releases/tag/v99.0.0"/></entry>
    </feed>"#;

    #[test]
    fn finds_newest_fork_release_including_prereleases() {
        let current = Version::parse("0.6.5-rc.10").unwrap();
        let installer = installer_from_feed(FEED, &current).unwrap().unwrap();
        assert_eq!(installer, "https://github.com/NiteFlightxx/OrcaSVN/releases/download/v0.6.5-rc.11/ForkSVN_0.6.5-rc.11_x64-setup.exe");
    }

    #[test]
    fn never_offers_same_or_older_version() {
        for current in ["0.6.5-rc.11", "0.6.5", "0.7.0-beta.1"] {
            assert!(installer_from_feed(FEED, &Version::parse(current).unwrap())
                .unwrap()
                .is_none());
        }
    }

    #[test]
    fn an_invalid_or_empty_feed_is_an_error() {
        let current = Version::parse("0.6.5-rc.10").unwrap();
        assert!(installer_from_feed("<feed><entry>", &current).is_err());
        assert!(installer_from_feed("<feed/>", &current).is_err());
    }
}
