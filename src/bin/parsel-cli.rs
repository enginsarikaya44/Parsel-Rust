//! parsel-cli: yapay zekâ ajanları ve betikler için komut satırı.
//! Kullanım:  parsel-cli <komut> anahtar=değer ...
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(parsel::cli_main(args));
}
