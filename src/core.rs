//! Arayüzden bağımsız mantık: ilk kurulum, masaüstü eşitleme, kuralların uygulanması.

use crate::config::{icon_px, spacing_factor, Config, Fence, Rule};
use crate::desktop;
use crate::i18n::tr;

/// Bir hücrenin boyutu (DIP)
pub fn cell_size(cfg: &Config, f: &Fence) -> (f32, f32) {
    let px = icon_px(f.icon_size.as_deref().unwrap_or(&cfg.data.general.icon_size));
    let k = spacing_factor(&f.spacing);
    ((px + 34.0) * k, (px + 44.0) * k)
}

pub const TITLE_H: f32 = 36.0;
pub const MARGIN: f32 = 5.0;

pub fn estimate_height(cfg: &Config, f: &Fence, n_items: usize, width_dip: f32) -> f32 {
    let (cw, ch) = cell_size(cfg, f);
    let cols = (((width_dip - 2.0 * MARGIN - 12.0) / cw).floor() as usize).max(1);
    let rows = n_items.div_ceil(cols).max(1);
    (TITLE_H + 2.0 * MARGIN + rows as f32 * ch + 12.0).min(700.0)
}

/// İlk açılış: dört bölme oluştur, masaüstünü kurallara göre dağıt. `area` = (x, y, w, h) fiziksel piksel.
pub fn first_run_setup(cfg: &mut Config, present: &[String], area: (i32, i32, i32, i32), scale: f32) {
    let (ax, ay, _aw, ah) = area;
    let names = [(tr("Masaüstü"), true), (tr("Programlar"), false), (tr("Klasörler"), false),
                 (tr("Dosyalar ve belgeler"), false)];
    let w = (270.0 * scale) as i32;
    let mut ids = vec![];
    for (n, catch) in names.iter() {
        ids.push(cfg.new_fence(n, 0, 0, w, 120, *catch));
    }
    let tab = |cfg: &Config, i: usize| cfg.fence(&ids[i]).unwrap().tabs[0].id.clone();
    let rule = |id: &str, value: &str, target: String| Rule {
        id: id.into(), enabled: true, field: "kind".into(), value: value.into(), target: Some(target),
    };
    cfg.data.rules = vec![
        rule("r-sys", "system", tab(cfg, 0)),
        rule("r-prog", "program", tab(cfg, 1)),
        rule("r-dir", "folder", tab(cfg, 2)),
        rule("r-file", "file", tab(cfg, 3)),
    ];
    sync(cfg, present);
    let gap = (12.0 * scale) as i32;
    let mut y = ay + (24.0 * scale) as i32;
    let mut heights = vec![];
    for id in &ids {
        let f = cfg.fence(id).unwrap().clone();
        let n = f.tabs[0].items.len().max(1);
        let h = (estimate_height(cfg, &f, n, w as f32 / scale) * scale) as i32;
        heights.push(h);
    }
    let rolled_h = ((TITLE_H + 2.0 * MARGIN) * scale) as i32;
    let total: i32 = heights.iter().sum::<i32>() + gap * 4;
    let mut rolled = vec![false; ids.len()];
    if total > ah {
        // en uzunları topla
        let mut order: Vec<usize> = (0..ids.len()).collect();
        order.sort_by_key(|&i| -heights[i]);
        let mut t = total;
        for i in order {
            if t <= ah {
                break;
            }
            t -= heights[i] - rolled_h;
            rolled[i] = true;
        }
    }
    for (i, id) in ids.iter().enumerate() {
        let f = cfg.fence_mut(id).unwrap();
        f.x = ax + (24.0 * scale) as i32;
        f.y = y;
        f.h = heights[i];
        f.rolled = rolled[i];
        y += if rolled[i] { rolled_h } else { heights[i] } + gap;
    }
    cfg.data.first_run = false;
}

/// Masaüstündeki öğelerle yapılandırmayı eşitler. Değişiklik olduysa true.
pub fn sync(cfg: &mut Config, present: &[String]) -> bool {
    let mut changed = false;
    let assigned = cfg.assigned_items();
    let loose = cfg.data.loose.clone();
    let is_present = |p: &String| present.iter().any(|x| x == p);

    let mut removed: Vec<String> = assigned
        .iter()
        .chain(loose.iter())
        .filter(|p| !is_present(p) && !desktop::exists(p))
        .cloned()
        .collect();
    removed.dedup();
    let mut new: Vec<String> =
        present.iter().filter(|p| !assigned.contains(p) && !loose.contains(p)).cloned().collect();

    // dışarıdan yeniden adlandırma: aynı klasörde bir kayıp + bir yeni -> yerinde değiştir
    if removed.len() == 1 && new.len() == 1 && assigned.contains(&removed[0]) && desktop::same_dir(&removed[0], &new[0]) {
        let (old, nw) = (removed[0].clone(), new[0].clone());
        if let Some((fi, ti)) = cfg.locate_item(&old) {
            let items = &mut cfg.data.fences[fi].tabs[ti].items;
            if let Some(i) = items.iter().position(|p| *p == old) {
                items[i] = nw;
            }
        }
        removed.clear();
        new.clear();
        changed = true;
    }
    for p in &removed {
        cfg.unassign(p);
        changed = true;
    }
    let catch = cfg.catch_all_tab();
    for p in new {
        let target = desktop::match_rules(&cfg.data.rules, &p).filter(|t| is_desktop_tab(cfg, t)).or(catch.clone());
        match target {
            Some(tid) => cfg.tab_mut(&tid).unwrap().items.push(p),
            None => cfg.data.loose.push(p),
        }
        changed = true;
    }
    changed
}

/// Bütün masaüstünü kurallara göre yeniden dağıtır. Taşınan öğe sayısını döndürür.
pub fn apply_rules_all(cfg: &mut Config, present: &[String]) -> usize {
    let mut moved = 0;
    for p in present {
        let Some(tid) = desktop::match_rules(&cfg.data.rules, p) else { continue };
        if !is_desktop_tab(cfg, &tid) {
            continue;
        }
        let Some((fi, ti)) = cfg.find_tab(&tid) else { continue };
        if cfg.locate_item(p) == Some((fi, ti)) {
            continue;
        }
        cfg.unassign(p);
        cfg.data.fences[fi].tabs[ti].items.push(p.clone());
        moved += 1;
    }
    if let Some(cid) = cfg.catch_all_tab() {
        let loose: Vec<String> = cfg.data.loose.iter().filter(|p| present.contains(p)).cloned().collect();
        for p in loose {
            cfg.data.loose.retain(|x| *x != p);
            cfg.tab_mut(&cid).unwrap().items.push(p);
            moved += 1;
        }
    }
    moved
}

/// Sekme var ve klasör portalı değil mi?
pub fn is_desktop_tab(cfg: &Config, tid: &str) -> bool {
    cfg.find_tab(tid).map(|(fi, ti)| !cfg.data.fences[fi].tabs[ti].is_portal()).unwrap_or(false)
}

/// Öğeleri bir sekmeye taşır (aynı sekmedeki sıralamayı korur). Portal sekmelerine dokunmaz.
pub fn move_items(cfg: &mut Config, paths: &[String], tid: &str, index: usize) {
    if !is_desktop_tab(cfg, tid) {
        return;
    }
    let Some((fi, ti)) = cfg.find_tab(tid) else { return };
    let before = cfg.data.fences[fi].tabs[ti].items.iter().take(index).filter(|p| paths.contains(p)).count();
    let mut index = index.saturating_sub(before);
    for p in paths {
        cfg.unassign(p);
    }
    let items = &mut cfg.data.fences[fi].tabs[ti].items;
    for p in paths {
        let i = index.min(items.len());
        items.insert(i, p.clone());
        index = i + 1;
    }
}

// ================================================================ klasör portalı
pub const PORTAL_LIMIT: usize = 1000;

/// Portal klasörünün içeriği: gizli dosyalar hariç, sıralanmış, en çok PORTAL_LIMIT öğe.
pub fn portal_list(folder: &str, sort: Option<&str>) -> Vec<String> {
    let mut items = desktop::scan_dirs(&[folder.to_string()], &[]);
    let how = sort.unwrap_or("type");
    desktop::sort_items(&mut items, how);
    if how == "name" {
        // klasörler önce
        items.sort_by_key(|p| !std::path::Path::new(p).is_dir());
    }
    items.truncate(PORTAL_LIMIT);
    items
}

// ================================================================ ekran düzenleri
/// Ekran düzeninin imzası: ekran dikdörtgenleri, sıralı. Örn. "0,0,1920,1080;1920,0,2560,1440"
pub fn layout_signature(rects: &[(i32, i32, i32, i32)]) -> String {
    let mut v: Vec<(i32, i32, i32, i32)> = rects.to_vec();
    v.sort();
    v.iter().map(|(x, y, w, h)| format!("{x},{y},{w},{h}")).collect::<Vec<_>>().join(";")
}

/// İnsanın okuyabileceği kısa açıklama: "2 ekran (1920×1080 + 2560×1440)"
pub fn describe_signature(sig: &str) -> String {
    let parts: Vec<String> = sig
        .split(';')
        .filter_map(|p| {
            let n: Vec<&str> = p.split(',').collect();
            (n.len() == 4).then(|| format!("{}×{}", n[2], n[3]))
        })
        .collect();
    format!("{} ({})", parts.len(), parts.join(" + "))
}

/// Geçerli yerleşimi bu ekran düzeni için kaydeder.
pub fn remember_layout(cfg: &mut Config, sig: &str) {
    let geoms = cfg
        .data
        .fences
        .iter()
        .map(|f| crate::config::Geom { id: f.id.clone(), x: f.x, y: f.y, w: f.w, h: f.h, rolled: f.rolled, docked: f.docked })
        .collect();
    cfg.data.layouts.insert(sig.to_string(), geoms);
}

/// Bu ekran düzeni için kayıtlı yerleşim varsa uygular. Uygulandıysa true.
pub fn restore_layout(cfg: &mut Config, sig: &str) -> bool {
    let Some(geoms) = cfg.data.layouts.get(sig).cloned() else { return false };
    let mut any = false;
    for g in geoms {
        if let Some(f) = cfg.fence_mut(&g.id) {
            (f.x, f.y, f.w, f.h, f.rolled, f.docked) = (g.x, g.y, g.w, g.h, g.rolled, g.docked);
            any = true;
        }
    }
    any
}

/// Hiçbir çalışma alanında görünmeyen bölmeleri ilk (birincil) çalışma alanına çeker.
/// `works`: (sol, üst, sağ, alt). Değişiklik olduysa true.
pub fn clamp_to(cfg: &mut Config, works: &[(i32, i32, i32, i32)]) -> bool {
    let Some(&(l, t, r, b)) = works.first() else { return false };
    let mut changed = false;
    let mut offset = 0;
    for f in cfg.data.fences.iter_mut() {
        // başlığın ortası bir ekranda mı?
        let (cx, cy) = (f.x + f.w / 2, f.y + 20);
        let visible = works.iter().any(|&(wl, wt, wr, wb)| cx >= wl && cx < wr && cy >= wt && cy < wb);
        if visible {
            continue;
        }
        f.w = f.w.min(r - l - 48);
        f.x = (l + 24 + offset).min(r - f.w - 24);
        f.y = (t + 24 + offset).min(b - 60);
        f.docked = false;
        offset += 32;
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup() -> (Config, Vec<String>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("parsel-test-{}", crate::util::rand_u32()));
        let desk = dir.join("Desktop");
        fs::create_dir_all(desk.join("Projeler")).unwrap();
        for n in ["Tarayıcı.lnk", "rapor.pdf", "foto.png", "notlar.txt"] {
            fs::write(desk.join(n), "x").unwrap();
        }
        let cfg = Config::load(dir.join("config.json"));
        let present = desktop::scan_dirs(&[desk.to_string_lossy().to_string()], &["shell:::{645FF040-5081-101B-9F08-00AA002F954E}".into()]);
        (cfg, present, desk)
    }

    #[test]
    fn first_run_distributes() {
        let (mut cfg, present, _) = setup();
        first_run_setup(&mut cfg, &present, (0, 0, 1920, 1040), 1.0);
        let names: Vec<(String, usize)> =
            cfg.data.fences.iter().map(|f| (f.tabs[0].name.clone(), f.tabs[0].items.len())).collect();
        assert_eq!(names.iter().map(|x| x.1).collect::<Vec<_>>(), vec![1, 1, 1, 3]);
        assert!(cfg.catch_all_tab().is_some());
        cfg.save().unwrap();
        let again = Config::load(cfg.path.clone());
        assert_eq!(again.data.fences.len(), 4);
    }

    #[test]
    fn sync_add_remove_rename() {
        let (mut cfg, present, desk) = setup();
        first_run_setup(&mut cfg, &present, (0, 0, 1920, 1040), 1.0);
        fs::write(desk.join("yeni.pdf"), "x").unwrap();
        let p2 = desktop::scan_dirs(&[desk.to_string_lossy().to_string()], &[]);
        assert!(sync(&mut cfg, &p2));
        let newp = desk.join("yeni.pdf").to_string_lossy().to_string();
        let (fi, _) = cfg.locate_item(&newp).unwrap();
        assert_eq!(cfg.data.fences[fi].tabs[0].name, "Dosyalar ve belgeler");
        // yeniden adlandır
        fs::rename(desk.join("yeni.pdf"), desk.join("eski.pdf")).unwrap();
        let p3 = desktop::scan_dirs(&[desk.to_string_lossy().to_string()], &[]);
        sync(&mut cfg, &p3);
        let renamed = desk.join("eski.pdf").to_string_lossy().to_string();
        assert_eq!(cfg.locate_item(&renamed), Some((fi, 0)));
        assert!(cfg.locate_item(&newp).is_none());
    }

    #[test]
    fn rules_and_move() {
        let (mut cfg, present, _) = setup();
        first_run_setup(&mut cfg, &present, (0, 0, 1920, 1040), 1.0);
        let fid = cfg.new_fence("PDF", 10, 10, 200, 200, false);
        let tid = cfg.fence(&fid).unwrap().tabs[0].id.clone();
        cfg.data.rules.insert(0, Rule { field: "ext".into(), value: ".pdf".into(), target: Some(tid.clone()), ..Default::default() });
        assert_eq!(apply_rules_all(&mut cfg, &present), 1);
        assert_eq!(cfg.fence(&fid).unwrap().tabs[0].items.len(), 1);
        let all = cfg.assigned_items();
        move_items(&mut cfg, &all[..2], &tid, 0);
        assert_eq!(cfg.fence(&fid).unwrap().tabs[0].items.len(), 3);
        cfg.delete_fence(&fid);
        assert_eq!(cfg.assigned_items().len(), present.len());
    }

    #[test]
    fn portal_and_layouts() {
        let (mut cfg, present, desk) = setup();
        first_run_setup(&mut cfg, &present, (0, 0, 1920, 1040), 1.0);
        // portal
        let sub = desk.join("Projeler");
        fs::write(sub.join("b.txt"), "x").unwrap();
        fs::create_dir_all(sub.join("alt")).unwrap();
        let list = portal_list(&sub.to_string_lossy(), None);
        assert_eq!(list.len(), 2);
        assert!(list[0].ends_with("alt"), "klasörler önce: {list:?}");
        let fid = cfg.new_fence("Projeler", 0, 0, 200, 200, false);
        let tid = cfg.fence(&fid).unwrap().tabs[0].id.clone();
        cfg.tab_mut(&tid).unwrap().folder = Some(sub.to_string_lossy().to_string());
        // kurallar ve taşıma portala yazmaz
        cfg.data.rules.insert(0, Rule { field: "ext".into(), value: ".pdf".into(), target: Some(tid.clone()), ..Default::default() });
        assert_eq!(apply_rules_all(&mut cfg, &present), 0);
        move_items(&mut cfg, &present[..1], &tid, 0);
        assert!(cfg.tab_mut(&tid).unwrap().items.is_empty());
        cfg.set_catch_all(&tid);
        assert_ne!(cfg.catch_all_tab(), Some(tid.clone()));
        // ekran düzenleri
        let one = layout_signature(&[(0, 0, 1920, 1080)]);
        let two = layout_signature(&[(1920, 0, 2560, 1440), (0, 0, 1920, 1080)]);
        assert_eq!(two, "0,0,1920,1080;1920,0,2560,1440");
        assert_eq!(describe_signature(&two), "2 (1920×1080 + 2560×1440)");
        cfg.fence_mut(&fid).unwrap().x = 2500;
        remember_layout(&mut cfg, &two);
        cfg.fence_mut(&fid).unwrap().x = 100;
        remember_layout(&mut cfg, &one);
        assert!(restore_layout(&mut cfg, &two));
        assert_eq!(cfg.fence(&fid).unwrap().x, 2500);
        // tek ekrana dönünce görünmeyen bölme çekilir
        assert!(clamp_to(&mut cfg, &[(0, 0, 1920, 1040)]));
        assert!(cfg.fence(&fid).unwrap().x < 1920);
        assert!(!clamp_to(&mut cfg, &[(0, 0, 1920, 1040)]));
        cfg.save().unwrap();
        assert_eq!(Config::load(cfg.path.clone()).data.layouts.len(), 2);
    }
}
