//! parsel-cli komutları. Uygulama açıksa adlandırılmış kanal üzerinden uygulamada, kapalıysa doğrudan
//! yapılandırma dosyası üzerinde çalışır. Çıktı her zaman JSON'dur (yapay zekâ ajanları için).

use serde_json::{json, Map, Value};
use std::path::Path;

use crate::config::{set_field, Config, Fence, General, Rule, Tab, FENCE_CHOICES, GENERAL_CHOICES, VERSION};
use crate::{core, desktop};

pub const HELP: &[(&str, &str)] = &[
    ("describe", "Bu açıklamayı, ayar anahtarlarını ve mevcut düzeni döndürür. İlk önce bunu çalıştırın."),
    ("list", "Bölmeleri, sekmeleri ve öğeleri listeler."),
    ("desktop", "Masaüstündeki tüm öğeleri ve hangi bölmede olduklarını listeler."),
    ("fence.create", "name=<ad> [x= y= w= h=] [items=[...]] [folder=<klasör yolu>] – yeni bölme; folder verilirse klasör portalı"),
    ("fence.rename", "fence=<id|ad> name=<yeni ad>"),
    ("fence.delete", "fence=<id|ad> – içindekiler Masaüstü bölmesine döner"),
    ("fence.set", "fence=<id|ad> key=<anahtar> value=<değer> – bölme ayarı (bkz. fence_keys)"),
    ("fence.move", "fence=<id|ad> [x= y= w= h=]"),
    ("fence.merge", "fence=<id|ad> into=<id|ad> – iki bölmeyi sekmeli tek bölme yapar"),
    ("tab.add", "fence=<id|ad> name=<ad> [folder=<klasör yolu>]"),
    ("tab.rename", "tab=<id|ad> name=<yeni ad>"),
    ("tab.delete", "tab=<id|ad>"),
    ("tab.detach", "tab=<id|ad> [x= y=] – sekmeyi ayrı bölme yapar"),
    ("item.move", "item=<yol|ad> to=<bölme/sekme adı|id> [index=n]"),
    ("item.remove", "item=<yol|ad> – bölmeden çıkarır (masaüstünde kalır)"),
    ("set", "key=<genel ayar> value=<değer> (bkz. general_keys)"),
    ("get", "[key=<genel ayar>]"),
    ("rules.list", "Sıralama kurallarını listeler."),
    ("rules.add", "field=kind|ext|name value=<değer> to=<sekme> [index=n] – kind: program|folder|file|document|image|system"),
    ("rules.delete", "id=<kural id>"),
    ("rules.apply", "Tüm masaüstünü kurallara göre yeniden dağıtır."),
    ("snapshot.save", "[name=<ad>] – düzenin anlık görüntüsü"),
    ("snapshot.list", ""),
    ("snapshot.restore", "name=<ad>|index=<n>"),
    ("backup.export", "path=<dosya.json>"),
    ("backup.import", "path=<dosya.json> – önce otomatik anlık görüntü alır"),
];

const MUTATING: &[&str] = &[
    "fence.create", "fence.rename", "fence.delete", "fence.set", "fence.move", "fence.merge", "tab.add",
    "tab.rename", "tab.delete", "tab.detach", "item.move", "item.remove", "set", "rules.add", "rules.delete",
    "rules.apply", "snapshot.save", "snapshot.restore", "backup.import",
];

type R = Result<Value, String>;

pub fn run(cfg: &mut Config, cmd: &Value, present: &[String]) -> Value {
    let name = cmd.get("cmd").and_then(|v| v.as_str()).unwrap_or("describe").to_string();
    match exec(cfg, &name, cmd, present) {
        Ok(v) => json!({"ok": true, "result": v, "mutated": MUTATING.contains(&name.as_str())}),
        Err(e) => json!({"ok": false, "error": e, "mutated": false}),
    }
}

fn s(a: &Value, k: &str) -> Option<String> {
    a.get(k).map(|v| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    })
}

fn i(a: &Value, k: &str) -> Option<i64> {
    a.get(k).and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
}

fn fence_ref(cfg: &Config, r: Option<String>) -> Result<String, String> {
    let r = r.ok_or("fence parametresi gerekli")?;
    if cfg.fence(&r).is_some() {
        return Ok(r);
    }
    let low = r.to_lowercase();
    cfg.data
        .fences
        .iter()
        .find(|f| f.tabs.iter().any(|t| t.name.to_lowercase() == low))
        .map(|f| f.id.clone())
        .ok_or(format!("bölme bulunamadı: {r}"))
}

fn tab_ref(cfg: &Config, r: Option<String>) -> Result<String, String> {
    let r = r.ok_or("tab/to parametresi gerekli")?;
    if cfg.find_tab(&r).is_some() {
        return Ok(r);
    }
    if let Some(f) = cfg.fence(&r) {
        return Ok(f.active_tab().id.clone());
    }
    let low = r.to_lowercase();
    for f in &cfg.data.fences {
        for t in &f.tabs {
            if t.name.to_lowercase() == low {
                return Ok(t.id.clone());
            }
        }
    }
    Err(format!("sekme/bölme bulunamadı: {r}"))
}

fn item_ref(cfg: &Config, r: Option<String>, present: &[String]) -> Result<String, String> {
    let r = r.ok_or("item parametresi gerekli")?;
    let mut pool = cfg.assigned_items();
    pool.extend(cfg.data.loose.iter().cloned());
    pool.extend(present.iter().cloned());
    if pool.contains(&r) || Path::new(&r).exists() {
        return Ok(r);
    }
    let low = r.to_lowercase();
    let mut hits: Vec<String> = pool
        .into_iter()
        .filter(|p| {
            desktop::display_name(p).to_lowercase() == low
                || Path::new(p).file_name().map(|n| n.to_string_lossy().to_lowercase() == low).unwrap_or(false)
        })
        .collect();
    hits.sort();
    hits.dedup();
    match hits.len() {
        1 => Ok(hits.remove(0)),
        0 => Err(format!("öğe bulunamadı: {r}")),
        _ => Err(format!("birden çok eşleşme: {hits:?}")),
    }
}

fn summary(cfg: &Config) -> Value {
    Value::Array(
        cfg.data
            .fences
            .iter()
            .map(|f| {
                let mut settings = serde_json::to_value(f).unwrap();
                if let Some(m) = settings.as_object_mut() {
                    for k in ["id", "x", "y", "w", "h", "rolled", "active", "tabs"] {
                        m.remove(k);
                    }
                }
                json!({
                    "id": f.id, "x": f.x, "y": f.y, "w": f.w, "h": f.h, "rolled": f.rolled,
                    "settings": settings,
                    "tabs": f.tabs.iter().map(|t| json!({
                        "id": t.id, "name": t.name, "desktop_fence": t.catch_all, "folder": t.folder,
                        "items": tab_items(t).iter().map(|p| json!({
                            "name": desktop::display_name(p), "path": p, "kind": desktop::kind_of(p)
                        })).collect::<Vec<_>>()
                    })).collect::<Vec<_>>()
                })
            })
            .collect(),
    )
}

fn tab_items(t: &Tab) -> Vec<String> {
    match &t.folder {
        Some(f) => core::portal_list(f, t.sort.as_deref()),
        None => t.items.clone(),
    }
}

fn check_folder(a: &Value) -> Result<Option<String>, String> {
    match s(a, "folder") {
        None => Ok(None),
        Some(f) if Path::new(&f).is_dir() => Ok(Some(f)),
        Some(f) => Err(format!("klasör bulunamadı: {f}")),
    }
}

fn keys_doc<T: serde::Serialize>(obj: &T, choices: &[(&str, &[&str])], skip: &[&str]) -> Value {
    let v = serde_json::to_value(obj).unwrap();
    let mut out = Map::new();
    for (k, val) in v.as_object().unwrap() {
        if skip.contains(&k.as_str()) {
            continue;
        }
        let d = match choices.iter().find(|(c, _)| c == k) {
            Some((_, ch)) => json!(ch),
            None => json!(match val {
                Value::Bool(_) => "bool",
                Value::Number(_) => "int",
                _ => "string|null",
            }),
        };
        out.insert(k.clone(), d);
    }
    Value::Object(out)
}

fn exec(cfg: &mut Config, name: &str, a: &Value, present: &[String]) -> R {
    match name {
        "describe" | "help" => Ok(json!({
            "app": "Parsel", "version": VERSION,
            "about": "Windows masaüstü düzenleyici. Masaüstü öğeleri 'bölme' (fence) adı verilen cam panellerde gösterilir. \
Bir bölmede birden çok sekme olabilir. 'folder' alanı dolu sekmeler klasör portalıdır: o klasörün içeriğini canlı gösterir, \
öğeleri item.move ile değiştirilemez. 'Masaüstü bölmesi' (desktop_fence) hiçbir kurala uymayan öğeleri toplar. \
Komutlar dosyaları taşımaz veya silmez, yalnızca nerede gösterildiklerini değiştirir. Değişiklikten önce snapshot.save çalıştırın.",
            "usage": "parsel-cli <komut> anahtar=değer ...  (değerler JSON olabilir)",
            "commands": HELP.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<Map<_, _>>(),
            "general_keys": keys_doc(&General::default(), GENERAL_CHOICES, &[]),
            "fence_keys": keys_doc(&Fence::default(), FENCE_CHOICES, &["id", "x", "y", "w", "h", "active", "tabs"]),
            "general": cfg.data.general,
            "fences": summary(cfg),
            "rules": cfg.data.rules,
        })),
        "list" => Ok(summary(cfg)),
        "desktop" => Ok(Value::Array(
            present
                .iter()
                .map(|p| {
                    let fence = cfg.locate_item(p).map(|(fi, ti)| cfg.data.fences[fi].tabs[ti].name.clone());
                    json!({"name": desktop::display_name(p), "path": p, "kind": desktop::kind_of(p), "fence": fence})
                })
                .collect(),
        )),
        "get" => {
            let g = serde_json::to_value(&cfg.data.general).unwrap();
            Ok(match s(a, "key") {
                Some(k) => g.get(&k).cloned().ok_or(format!("bilinmeyen ayar: {k}"))?,
                None => g,
            })
        }
        "set" => {
            let k = s(a, "key").ok_or("key gerekli")?;
            let v = a.get("value").cloned().unwrap_or(Value::Null);
            set_field(&mut cfg.data.general, &k, v, GENERAL_CHOICES)?;
            Ok(serde_json::to_value(&cfg.data.general).unwrap().get(&k).cloned().unwrap_or_default())
        }
        "fence.create" => {
            let folder = check_folder(a)?;
            let id = cfg.new_fence(
                &s(a, "name").unwrap_or_else(|| "Yeni bölme".into()),
                i(a, "x").unwrap_or(80) as i32,
                i(a, "y").unwrap_or(80) as i32,
                i(a, "w").unwrap_or(270) as i32,
                i(a, "h").unwrap_or(220) as i32,
                false,
            );
            if folder.is_some() {
                cfg.fence_mut(&id).unwrap().tabs[0].folder = folder;
            } else if cfg.catch_all_tab().is_none() {
                cfg.fence_mut(&id).unwrap().tabs[0].catch_all = true;
            }
            let tid = cfg.fence(&id).unwrap().tabs[0].id.clone();
            if let Some(Value::Array(items)) = a.get("items") {
                let refs: Vec<String> = items.iter().map(|v| v.as_str().unwrap_or_default().to_string()).collect();
                let mut paths = vec![];
                for r in refs {
                    paths.push(item_ref(cfg, Some(r), present)?);
                }
                core::move_items(cfg, &paths, &tid, 0);
            }
            Ok(json!({"id": id, "tab": tid}))
        }
        "fence.rename" => {
            let fid = fence_ref(cfg, s(a, "fence"))?;
            let n = s(a, "name").ok_or("name gerekli")?;
            cfg.fence_mut(&fid).unwrap().active_tab_mut().name = n;
            Ok(json!({"id": fid}))
        }
        "fence.delete" => {
            let fid = fence_ref(cfg, s(a, "fence"))?;
            cfg.delete_fence(&fid);
            Ok(json!({"deleted": fid}))
        }
        "fence.set" => {
            let fid = fence_ref(cfg, s(a, "fence"))?;
            let k = s(a, "key").ok_or("key gerekli")?;
            if ["id", "tabs", "active"].contains(&k.as_str()) {
                return Err(format!("{k} değiştirilemez"));
            }
            let v = a.get("value").cloned().unwrap_or(Value::Null);
            let f = cfg.fence_mut(&fid).unwrap();
            set_field(f, &k, v, FENCE_CHOICES)?;
            Ok(serde_json::to_value(&*f).unwrap().get(&k).cloned().unwrap_or_default())
        }
        "fence.move" => {
            let fid = fence_ref(cfg, s(a, "fence"))?;
            let f = cfg.fence_mut(&fid).unwrap();
            if let Some(v) = i(a, "x") { f.x = v as i32 }
            if let Some(v) = i(a, "y") { f.y = v as i32 }
            if let Some(v) = i(a, "w") { f.w = v as i32 }
            if let Some(v) = i(a, "h") { f.h = v as i32 }
            Ok(json!({"x": f.x, "y": f.y, "w": f.w, "h": f.h}))
        }
        "fence.merge" => {
            let src = fence_ref(cfg, s(a, "fence"))?;
            let dst = fence_ref(cfg, s(a, "into"))?;
            if src == dst {
                return Err("aynı bölme".into());
            }
            let si = cfg.fence_idx(&src).unwrap();
            let f = cfg.data.fences.remove(si);
            let d = cfg.fence_mut(&dst).unwrap();
            d.tabs.extend(f.tabs);
            Ok(json!({"id": dst, "tabs": d.tabs.iter().map(|t| t.name.clone()).collect::<Vec<_>>()}))
        }
        "tab.add" => {
            let fid = fence_ref(cfg, s(a, "fence"))?;
            let t = Tab { name: s(a, "name").unwrap_or_else(|| "Yeni sekme".into()), folder: check_folder(a)?, ..Default::default() };
            let tid = t.id.clone();
            cfg.fence_mut(&fid).unwrap().tabs.push(t);
            Ok(json!({"tab": tid}))
        }
        "tab.rename" => {
            let tid = tab_ref(cfg, s(a, "tab"))?;
            cfg.tab_mut(&tid).unwrap().name = s(a, "name").ok_or("name gerekli")?;
            Ok(json!({"tab": tid}))
        }
        "tab.delete" => {
            let tid = tab_ref(cfg, s(a, "tab"))?;
            cfg.delete_tab(&tid);
            Ok(json!({"deleted": tid}))
        }
        "tab.detach" => {
            let tid = tab_ref(cfg, s(a, "tab"))?;
            let (fi, ti) = cfg.find_tab(&tid).unwrap();
            if cfg.data.fences[fi].tabs.len() < 2 {
                return Err("bölmede tek sekme var".into());
            }
            let f = &mut cfg.data.fences[fi];
            let t = f.tabs.remove(ti);
            f.active = f.active.min(f.tabs.len() - 1);
            let nf = Fence {
                x: i(a, "x").map(|v| v as i32).unwrap_or(f.x + 30),
                y: i(a, "y").map(|v| v as i32).unwrap_or(f.y + 30),
                w: f.w,
                h: f.h,
                tabs: vec![t],
                ..Default::default()
            };
            let id = nf.id.clone();
            cfg.data.fences.push(nf);
            Ok(json!({"id": id}))
        }
        "item.move" => {
            let p = item_ref(cfg, s(a, "item"), present)?;
            let tid = tab_ref(cfg, s(a, "to"))?;
            let idx = i(a, "index").map(|v| v as usize).unwrap_or(usize::MAX);
            core::move_items(cfg, std::slice::from_ref(&p), &tid, idx);
            let (fi, ti) = cfg.find_tab(&tid).unwrap();
            Ok(json!({"item": p, "tab": cfg.data.fences[fi].tabs[ti].name}))
        }
        "item.remove" => {
            let p = item_ref(cfg, s(a, "item"), present)?;
            cfg.unassign(&p);
            cfg.data.loose.push(p.clone());
            Ok(json!({"item": p}))
        }
        "rules.list" => Ok(serde_json::to_value(&cfg.data.rules).unwrap()),
        "rules.add" => {
            let tid = tab_ref(cfg, s(a, "to"))?;
            let field = s(a, "field").unwrap_or_else(|| "ext".into());
            if !["kind", "ext", "name"].contains(&field.as_str()) {
                return Err("field: kind | ext | name".into());
            }
            let r = Rule { field, value: s(a, "value").unwrap_or_default(), target: Some(tid), ..Default::default() };
            let idx = i(a, "index").map(|v| v as usize).unwrap_or(0).min(cfg.data.rules.len());
            cfg.data.rules.insert(idx, r.clone());
            Ok(serde_json::to_value(r).unwrap())
        }
        "rules.delete" => {
            let id = s(a, "id").ok_or("id gerekli")?;
            let n = cfg.data.rules.len();
            cfg.data.rules.retain(|r| r.id != id);
            if cfg.data.rules.len() == n {
                return Err(format!("kural bulunamadı: {id}"));
            }
            Ok(json!({"deleted": id}))
        }
        "rules.apply" => Ok(json!({"moved": core::apply_rules_all(cfg, present)})),
        "snapshot.save" => Ok(json!({"name": cfg.snapshot_save(&s(a, "name").unwrap_or_default())})),
        "snapshot.list" => Ok(Value::Array(
            cfg.data.snapshots.iter().enumerate().map(|(i, s)| json!({"index": i, "name": s.name, "date": s.date})).collect(),
        )),
        "snapshot.restore" => {
            let idx = match i(a, "index") {
                Some(v) => Some(v as usize),
                None => {
                    let n = s(a, "name").unwrap_or_default();
                    cfg.data.snapshots.iter().position(|x| x.name == n)
                }
            };
            let idx = idx.filter(|&i| i < cfg.data.snapshots.len()).ok_or("anlık görüntü bulunamadı")?;
            let name = cfg.data.snapshots[idx].name.clone();
            cfg.snapshot_restore(idx);
            core::sync(cfg, present);
            Ok(json!({"restored": name}))
        }
        "backup.export" => {
            let p = s(a, "path").ok_or("path gerekli")?;
            cfg.export(Path::new(&p))?;
            Ok(json!({"path": p}))
        }
        "backup.import" => {
            let p = s(a, "path").ok_or("path gerekli")?;
            cfg.import(Path::new(&p))?;
            core::sync(cfg, present);
            Ok(json!({"imported": p}))
        }
        other => Err(format!("bilinmeyen komut: {other}. 'describe' ile listeyi görün.")),
    }
}

/// `anahtar=değer` bağımsız değişkenlerini JSON komutuna çevirir.
pub fn parse_args(args: &[String]) -> Result<Value, String> {
    let mut m = Map::new();
    let Some(first) = args.first() else { return Ok(json!({"cmd": "describe"})) };
    m.insert("cmd".into(), json!(first));
    for a in &args[1..] {
        let (k, v) = a.split_once('=').ok_or(format!("Geçersiz bağımsız değişken: {a} (anahtar=değer bekleniyordu)"))?;
        let k = k.trim_start_matches('-');
        let val = serde_json::from_str::<Value>(v).unwrap_or_else(|_| json!(v));
        m.insert(k.into(), val);
    }
    Ok(Value::Object(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_flow() {
        let dir = std::env::temp_dir().join(format!("parsel-cli-{}", crate::util::rand_u32()));
        let desk = dir.join("Desktop");
        std::fs::create_dir_all(&desk).unwrap();
        for n in ["Steam.url", "fatura kasım.pdf", "fatura ekim.pdf", "plan.docx"] {
            std::fs::write(desk.join(n), "x").unwrap();
        }
        let present = desktop::scan_dirs(&[desk.to_string_lossy().to_string()], &[]);
        let mut cfg = Config::load(dir.join("config.json"));
        core::first_run_setup(&mut cfg, &present, (0, 0, 1920, 1040), 1.0);
        let run1 = |cfg: &mut Config, args: &[&str]| {
            let v = parse_args(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
            run(cfg, &v, &present)
        };
        assert_eq!(run1(&mut cfg, &["fence.create", "name=Faturalar", "x=1500"])["ok"], true);
        assert_eq!(run1(&mut cfg, &["rules.add", "field=name", "value=fatura", "to=Faturalar"])["ok"], true);
        let r = run1(&mut cfg, &["rules.apply"]);
        assert_eq!(r["result"]["moved"], 2, "{r}");
        assert_eq!(run1(&mut cfg, &["item.move", "item=Steam", "to=Faturalar"])["ok"], true);
        assert_eq!(run1(&mut cfg, &["fence.set", "fence=Faturalar", "key=tint", "value=#E74856"])["ok"], true);
        assert_eq!(run1(&mut cfg, &["fence.set", "fence=Faturalar", "key=opacity", "value=bogus"])["ok"], false);
        assert_eq!(run1(&mut cfg, &["fence.set", "fence=Faturalar", "key=lock", "value=true"])["result"], true);
        assert_eq!(run1(&mut cfg, &["set", "key=spacing", "value=12"])["result"], 12);
        assert_eq!(run1(&mut cfg, &["fence.merge", "fence=Klasörler", "into=Programlar"])["ok"], true);
        assert_eq!(cfg.data.fences.len(), 4);
        assert_eq!(run1(&mut cfg, &["snapshot.save", "name=t"])["ok"], true);
        assert_eq!(run1(&mut cfg, &["snapshot.restore", "name=t"])["ok"], true);
        let d = run1(&mut cfg, &["describe"]);
        assert!(d["result"]["general_keys"]["theme"].is_array());
        assert_eq!(run1(&mut cfg, &["nope"])["ok"], false);
        let folder = format!("folder={}", desk.to_string_lossy());
        let r = run1(&mut cfg, &["fence.create", "name=Portal", &folder]);
        assert_eq!(r["ok"], true, "{r}");
        let l = run1(&mut cfg, &["list"]);
        let portal = l["result"].as_array().unwrap().iter().find(|f| f["tabs"][0]["name"] == "Portal").unwrap().clone();
        assert_eq!(portal["tabs"][0]["items"].as_array().unwrap().len(), 4);
        assert_eq!(run1(&mut cfg, &["fence.create", "name=X", "folder=/yok/böyle"])["ok"], false);
    }
}
