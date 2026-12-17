//! Otomatik güncelleme: denetleme, indirme, doğrulama ve kurulum.

use std::path::PathBuf;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use super::app::app;
use crate::config::VERSION;
use crate::i18n::{tr, trf};
use crate::update::{self, Asset, Plan, Release};
use crate::win::{http, shell};

pub const WM_APP_UPDATE: u32 = WM_APP + 40;

#[derive(Clone, Debug)]
pub enum State {
    Idle,
    Checking,
    UpToDate(String),
    Available(Release, Plan),
    Downloading(Release, u8),
    Installing,
    Error(String),
}

pub enum Msg {
    Checked(Result<Release, String>, bool),
    Progress(u8),
    Downloaded(Result<(Plan, Vec<PathBuf>), String>),
}

fn post(m: Msg) {
    let h = app().msg;
    let p = Box::into_raw(Box::new(m));
    unsafe {
        if PostMessageW(Some(h), WM_APP_UPDATE, WPARAM(0), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

/// Kurulum sihirbazıyla mı kuruldu?
pub fn is_installed() -> bool {
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    exe.contains("\\appdata\\local\\programs\\parsel\\")
}

pub fn status_text(s: &State) -> String {
    match s {
        State::Idle => tr("Henüz denetlenmedi"),
        State::Checking => tr("Denetleniyor…"),
        State::UpToDate(t) => trf("Parsel güncel · son denetim {}", &[t]),
        State::Available(r, _) => trf("Yeni sürüm hazır: {}", &[&r.version]),
        State::Downloading(r, p) => trf("{} indiriliyor… %{}", &[&r.version, p]),
        State::Installing => tr("Kuruluyor, Parsel yeniden başlayacak…"),
        State::Error(e) => trf("Güncelleme denetlenemedi: {}", &[e]),
    }
}

/// Güncellemeyi denetler. `manual`: kullanıcı istedi (hatalar gösterilir, bildirim balonu yok).
pub fn check(manual: bool) {
    let a = app();
    if matches!(a.update, State::Checking | State::Downloading(..) | State::Installing) {
        return;
    }
    let repo = a.cfg.data.general.update_repo.clone();
    let Some(url) = update::api_url(&repo) else {
        if manual {
            a.update = State::Error(tr("önce Güncelleme kaynağı alanına GitHub deposunu (sahip/ad) girin"));
            a.settings_changed();
        }
        return;
    };
    a.update = State::Checking;
    a.settings_changed();
    std::thread::spawn(move || {
        let r = http::get(&url, Some("application/vnd.github+json"), |_, _| {})
            .and_then(|b| update::parse_release(&String::from_utf8_lossy(&b)));
        post(Msg::Checked(r, manual));
    });
}

/// İndir, doğrula, kur.
pub fn install() {
    let a = app();
    let State::Available(rel, plan) = a.update.clone() else { return };
    a.update = State::Downloading(rel.clone(), 0);
    a.settings_changed();
    std::thread::spawn(move || {
        let r = download(&rel, &plan).map(|paths| (plan, paths));
        post(Msg::Downloaded(r));
    });
}

fn download(rel: &Release, plan: &Plan) -> Result<Vec<PathBuf>, String> {
    let assets: Vec<Asset> = match plan {
        Plan::Installer(a) => vec![a.clone()],
        Plan::Portable(v) => v.clone(),
    };
    let sums = match update::sums_asset(rel) {
        Some(s) => Some(String::from_utf8_lossy(&http::get(&s.url, None, |_, _| {})?).to_string()),
        None => None,
    };
    let dir = std::env::temp_dir().join("Parsel-Update");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let total: u64 = assets.iter().map(|a| a.size).sum::<u64>().max(1);
    let mut done: u64 = 0;
    let mut last = 0u8;
    let mut out = vec![];
    for asset in &assets {
        let data = http::get(&asset.url, Some("application/octet-stream"), |got, _| {
            let pct = (((done + got) * 100) / total).min(99) as u8;
            if pct >= last + 3 {
                last = pct;
                post(Msg::Progress(pct));
            }
        })?;
        update::verify(&data, asset, sums.as_deref())?;
        done += data.len() as u64;
        let path = dir.join(&asset.name);
        std::fs::write(&path, &data).map_err(|e| format!("{}: {e}", asset.name))?;
        out.push(path);
    }
    crate::util::log(&format!(
        "güncelleme indirildi: {} ({})",
        rel.version,
        if sums.is_some() { "SHA-256 doğrulandı" } else { "SHA256SUMS yok, yalnızca boyut doğrulandı" }
    ));
    Ok(out)
}

pub fn on_message(m: Msg) {
    let a = app();
    match m {
        Msg::Checked(Ok(rel), manual) => {
            if update::is_newer(&rel.version, VERSION) {
                match update::choose_plan(&rel, is_installed()) {
                    Some(plan) => {
                        let v = rel.version.clone();
                        a.update = State::Available(rel, plan);
                        if !manual {
                            a.notify(&trf("Parsel {} hazır", &[&v]), &tr("Güncellemek için tıklayın."));
                        }
                    }
                    None => a.update = State::Error(trf("{} sürümünde uygun dosya yok (parsel.exe ya da Parsel-Setup-*.exe)", &[&rel.version])),
                }
            } else {
                a.update = State::UpToDate(crate::util::now_string());
            }
        }
        Msg::Checked(Err(e), manual) => {
            crate::util::log(&format!("güncelleme denetimi: {e}"));
            a.update = if manual { State::Error(e) } else { State::Idle };
        }
        Msg::Progress(p) => {
            if let State::Downloading(r, _) = &a.update {
                a.update = State::Downloading(r.clone(), p);
            }
        }
        Msg::Downloaded(Err(e)) => {
            crate::util::log(&format!("güncelleme indirilemedi: {e}"));
            a.update = State::Error(e);
        }
        Msg::Downloaded(Ok((plan, paths))) => {
            a.update = State::Installing;
            a.settings_changed();
            match apply(&plan, &paths) {
                Ok(()) => {
                    a.save_now();
                    a.quit();
                }
                Err(e) => {
                    crate::util::log(&format!("güncelleme kurulamadı: {e}"));
                    a.update = State::Error(e);
                }
            }
        }
    }
    a.settings_changed();
}

fn apply(plan: &Plan, paths: &[PathBuf]) -> Result<(), String> {
    let pid = std::process::id();
    match plan {
        Plan::Installer(_) => {
            let setup = paths.first().ok_or("kurulum dosyası yok")?;
            // sessiz kurulum: Parsel'i kapatır, dosyaları değiştirir, sonra yeniden başlatır
            shell::launch(&setup.to_string_lossy(), "/SILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS")?;
            Ok(())
        }
        Plan::Portable(_) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let dir = exe.parent().ok_or("program klasörü bulunamadı")?.to_path_buf();
            let mut replaced: Vec<(PathBuf, PathBuf)> = vec![];
            for p in paths {
                let name = p.file_name().unwrap_or_default();
                let target = if name.to_string_lossy().eq_ignore_ascii_case("parsel.exe") { exe.clone() } else { dir.join(name) };
                let old = target.with_extension("exe.old");
                let _ = std::fs::remove_file(&old);
                let had = target.exists();
                if had {
                    if let Err(e) = std::fs::rename(&target, &old) {
                        rollback(&replaced);
                        return Err(format!("{}: {e}", target.display()));
                    }
                }
                if let Err(e) = std::fs::copy(p, &target) {
                    if had {
                        let _ = std::fs::rename(&old, &target);
                    }
                    rollback(&replaced);
                    return Err(format!("{}: {e}", target.display()));
                }
                replaced.push((target, old));
            }
            shell::launch(&exe.to_string_lossy(), &format!("--wait-pid={pid} --updated"))?;
            Ok(())
        }
    }
}

fn rollback(done: &[(PathBuf, PathBuf)]) {
    for (target, old) in done {
        let _ = std::fs::remove_file(target);
        let _ = std::fs::rename(old, target);
    }
}

/// Önceki güncellemeden kalan .old dosyalarını siler.
pub fn cleanup_old() {
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        for name in ["parsel.exe.old", "parsel-cli.exe.old"] {
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("Parsel-Update"));
}
