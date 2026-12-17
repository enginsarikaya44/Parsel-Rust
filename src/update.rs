//! Otomatik güncelleme: platformdan bağımsız kısım.
//! Kaynak: GitHub Releases (https://api.github.com/repos/<sahip>/<ad>/releases/latest)

use serde_json::Value;
use sha2::{Digest, Sha256};

/// "v1.10.2" / "1.10.2-beta" -> (1, 10, 2). Ön sürüm etiketi yok sayılır.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+', ' ']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u32>());
    let major = it.next()?.ok()?;
    let minor = it.next().unwrap_or(Ok(0)).ok()?;
    let patch = it.next().unwrap_or(Ok(0)).ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub assets: Vec<Asset>,
}

pub fn api_url(repo: &str) -> Option<String> {
    let repo = repo.trim().trim_start_matches("https://github.com/").trim_end_matches('/').trim_end_matches(".git");
    let mut parts = repo.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    (ok(owner) && ok(name) && parts.next().is_none())
        .then(|| format!("https://api.github.com/repos/{owner}/{name}/releases/latest"))
}

/// GitHub "latest release" JSON yanıtını ayrıştırır.
pub fn parse_release(json: &str) -> Result<Release, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("geçersiz yanıt: {e}"))?;
    if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
        if v.get("tag_name").is_none() {
            return Err(format!("GitHub: {msg}"));
        }
    }
    let tag = v.get("tag_name").and_then(|t| t.as_str()).ok_or("sürüm etiketi yok")?;
    if parse_version(tag).is_none() {
        return Err(format!("sürüm etiketi anlaşılamadı: {tag}"));
    }
    let assets = v
        .get("assets")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    Some(Asset {
                        name: a.get("name")?.as_str()?.to_string(),
                        url: a.get("browser_download_url")?.as_str()?.to_string(),
                        size: a.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        notes: v.get("body").and_then(|b| b.as_str()).unwrap_or("").trim().to_string(),
        page: v.get("html_url").and_then(|b| b.as_str()).unwrap_or("").to_string(),
        assets,
    })
}

/// Nasıl güncellenecek?
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// Kurulum sihirbazını sessiz çalıştır
    Installer(Asset),
    /// Taşınabilir kullanım: exe dosyalarını yerinde değiştir (parsel.exe [+ parsel-cli.exe])
    Portable(Vec<Asset>),
}

/// Kurulu kullanımda kurulum dosyası, taşınabilir kullanımda exe dosyaları tercih edilir.
pub fn choose_plan(rel: &Release, installed: bool) -> Option<Plan> {
    let lower = |a: &Asset| a.name.to_lowercase();
    let installer = rel.assets.iter().find(|a| {
        let n = lower(a);
        n.starts_with("parsel-setup") && n.ends_with(".exe")
    });
    let exe = rel.assets.iter().find(|a| lower(a) == "parsel.exe");
    let cli = rel.assets.iter().find(|a| lower(a) == "parsel-cli.exe");
    match (installed, installer, exe) {
        (true, Some(i), _) => Some(Plan::Installer(i.clone())),
        (false, _, Some(e)) => Some(Plan::Portable(std::iter::once(e.clone()).chain(cli.cloned()).collect())),
        (_, Some(i), None) => Some(Plan::Installer(i.clone())),
        (true, None, Some(e)) => Some(Plan::Portable(std::iter::once(e.clone()).chain(cli.cloned()).collect())),
        _ => None,
    }
}

/// SHA256SUMS dosyası (varsa) bulunur: "SHA256SUMS", "SHA256SUMS.txt", "checksums.txt"
pub fn sums_asset(rel: &Release) -> Option<Asset> {
    rel.assets
        .iter()
        .find(|a| matches!(a.name.to_lowercase().as_str(), "sha256sums" | "sha256sums.txt" | "checksums.txt"))
        .cloned()
}

/// "<hex>  <dosya>" satırlarından dosyanın özetini bulur (sha256sum ve PowerShell biçimleri).
pub fn expected_hash(sums: &str, file: &str) -> Option<String> {
    for line in sums.lines() {
        let line = line.trim();
        let mut parts = line.split_whitespace();
        let (Some(a), Some(b)) = (parts.next(), parts.next()) else { continue };
        let b = b.trim_start_matches('*');
        let (hash, name) = if a.len() == 64 && a.chars().all(|c| c.is_ascii_hexdigit()) { (a, b) } else { (b, a) };
        if hash.len() == 64 && name.eq_ignore_ascii_case(file) {
            return Some(hash.to_lowercase());
        }
    }
    None
}

pub fn sha256_hex(data: &[u8]) -> String {
    let d = Sha256::digest(data);
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// İndirileni doğrular: boyut ve (varsa) SHA-256.
pub fn verify(data: &[u8], asset: &Asset, sums: Option<&str>) -> Result<(), String> {
    if asset.size > 0 && data.len() as u64 != asset.size {
        return Err(format!("dosya eksik indi ({} / {} bayt)", data.len(), asset.size));
    }
    if let Some(s) = sums {
        match expected_hash(s, &asset.name) {
            Some(h) if h == sha256_hex(data) => {}
            Some(_) => return Err(format!("{} doğrulanamadı: SHA-256 özeti eşleşmiyor", asset.name)),
            None => return Err(format!("{} için SHA-256 özeti bulunamadı", asset.name)),
        }
    }
    if data.len() < 2 || &data[..2] != b"MZ" {
        return Err(format!("{} geçerli bir Windows programı değil", asset.name));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "tag_name": "v1.2.0", "html_url": "https://github.com/a/parsel/releases/tag/v1.2.0",
      "body": "- Yeni: otomatik güncelleme",
      "assets": [
        {"name": "Parsel-Setup-1.2.0.exe", "browser_download_url": "https://x/setup", "size": 10},
        {"name": "parsel.exe", "browser_download_url": "https://x/parsel.exe", "size": 4},
        {"name": "parsel-cli.exe", "browser_download_url": "https://x/cli", "size": 3},
        {"name": "SHA256SUMS.txt", "browser_download_url": "https://x/sums", "size": 100}
      ]}"#;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v1.10.2-beta"), Some((1, 10, 2)));
        assert_eq!(parse_version("2"), Some((2, 0, 0)));
        assert!(is_newer("v1.10.0", "1.9.9"));
        assert!(!is_newer("1.1.0", "1.1.0"));
        assert!(!is_newer("garbage", "1.0.0"));
    }

    #[test]
    fn release_and_plan() {
        let r = parse_release(SAMPLE).unwrap();
        assert_eq!(r.version, "1.2.0");
        assert_eq!(r.assets.len(), 4);
        assert!(matches!(choose_plan(&r, true), Some(Plan::Installer(a)) if a.name.starts_with("Parsel-Setup")));
        match choose_plan(&r, false) {
            Some(Plan::Portable(v)) => assert_eq!(v.len(), 2),
            other => panic!("{other:?}"),
        }
        assert_eq!(sums_asset(&r).unwrap().name, "SHA256SUMS.txt");
        assert!(parse_release(r#"{"message": "Not Found"}"#).unwrap_err().contains("Not Found"));
        assert_eq!(api_url("ali/parsel").unwrap(), "https://api.github.com/repos/ali/parsel/releases/latest");
        assert_eq!(api_url("https://github.com/ali/parsel/").unwrap(), "https://api.github.com/repos/ali/parsel/releases/latest");
        assert!(api_url("ali").is_none());
        assert!(api_url("ali/par sel").is_none());
    }

    #[test]
    fn hashes() {
        let data = b"MZ hello";
        let h = sha256_hex(data);
        let asset = Asset { name: "parsel.exe".into(), url: String::new(), size: data.len() as u64 };
        let sums = format!("{h}  parsel.exe\nabc  other.exe\n");
        assert!(verify(data, &asset, Some(&sums)).is_ok());
        // PowerShell biçimi: dosya önce
        assert!(verify(data, &asset, Some(&format!("parsel.exe {}", h.to_uppercase()))).is_ok());
        let bad = format!("{}  parsel.exe", "0".repeat(64));
        assert!(verify(data, &asset, Some(&bad)).is_err());
        assert!(verify(b"MZ", &asset, None).is_err()); // boyut
        let notexe = Asset { size: 5, ..asset.clone() };
        assert!(verify(b"hello", &notexe, None).is_err());
    }
}
