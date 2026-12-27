//! Prints what the app reads from a fund house's portfolio workbook, to check it
//! against the published factsheet:
//! `cargo run --example read_holdings -- <ppfas|tata> <file.xlsx>`

use aifrs_backend::holdings::{House, sheet};

fn main() {
    let mut args = std::env::args().skip(1);
    let house = match args.next().as_deref() {
        Some("ppfas") => House::Ppfas,
        Some("tata") => House::Tata,
        _ => {
            eprintln!("usage: read_holdings <ppfas|tata> <file.xlsx>");
            std::process::exit(2);
        }
    };
    let path = args.next().expect("the file to read");
    let bytes = std::fs::read(&path).expect("the file could not be read");
    let schemes = sheet::schemes(&bytes, house.scale()).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    for scheme in schemes {
        let total: f64 = scheme.securities.iter().map(|s| s.weight).sum();
        println!(
            "\n{} | as of {:?} | {} securities | {:.2}% of net assets",
            scheme.name,
            scheme.as_of,
            scheme.securities.len(),
            total * 100.0
        );
        let mut largest = scheme.securities.clone();
        largest.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        for s in largest.iter().take(10) {
            println!("  {:6.2}%  {}  {}", s.weight * 100.0, s.isin, s.name);
        }
    }
}
