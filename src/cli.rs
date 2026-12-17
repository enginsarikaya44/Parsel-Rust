//! parsel-cli giriş noktası (ortak kod).

use serde_json::{json, Value};

use crate::commands;
use crate::config::Config;

const USAGE: &str = "parsel-cli: Parsel masaüstü düzenleyicisini komut satırından yönetir.

Kullanım:  parsel-cli <komut> anahtar=değer ...
Örnek:     parsel-cli describe
           parsel-cli fence.create name=\"Belgeler\" w=320
           parsel-cli rules.add field=ext value=\".pdf,.docx\" to=\"Belgeler\"
           parsel-cli rules.apply
";

/// Masaüstünü tarar (platforma göre).
pub fn scan_present() -> Vec<String> {
    #[cfg(any(windows, wincheck))]
    {
        return crate::win::shell::scan_desktop();
    }
    #[allow(unreachable_code)]
    {
        let home = std::env::var("HOME").unwrap_or_default();
        crate::desktop::scan_dirs(&[format!("{home}/Desktop")], &[])
    }
}

pub fn cli_main(args: Vec<String>) -> i32 {
    let mut args = args;
    if matches!(args.first().map(|s| s.as_str()), Some("-h" | "--help" | "help")) {
        println!("{USAGE}");
        args = vec!["describe".into()];
    }
    let payload = match commands::parse_args(&args) {
        Ok(p) => p,
        Err(e) => {
            println!("{}", json!({"ok": false, "error": e}));
            return 2;
        }
    };
    #[cfg(any(windows, wincheck))]
    let res: Option<Value> = {
        crate::win::ipc::send_to_running(&payload, 8000).map(|mut v| {
            v["via"] = json!("app");
            v
        })
    };
    #[cfg(not(any(windows, wincheck)))]
    let res: Option<Value> = None;
    let res = res.unwrap_or_else(|| {
        let mut cfg = Config::load_default();
        let mut v = commands::run(&mut cfg, &payload, &scan_present());
        if v["mutated"] == true {
            let _ = cfg.save();
        }
        v["via"] = json!("config-file (Parsel çalışmıyor; değişiklikler bir sonraki açılışta görünür)");
        v
    });
    println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
    if res["ok"] == true { 0 } else { 1 }
}
