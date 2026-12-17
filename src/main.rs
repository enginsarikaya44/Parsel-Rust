#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(any(windows, wincheck))]
    {
        std::process::exit(parsel::ui::app::main());
    }
    #[allow(unreachable_code)]
    {
        eprintln!("Parsel yalnızca Windows'ta çalışır.");
    }
}
