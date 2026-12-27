//! Writes the invented statements into the folder given, for the app's tests.
//! Every person, number and holding in them is made up.

#[path = "../tests/support/statement.rs"]
mod invented;

fn main() {
    let folder = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder to write in"));
    let files = [
        ("detailed.pdf", invented::detailed("31-Dec-2025")),
        ("summary.pdf", invented::summary()),
        ("nsdl.pdf", invented::nsdl()),
        ("cdsl.pdf", invented::cdsl()),
    ];
    for (name, pages) in files {
        let bytes = invented::pdf(&pages, invented::PASSWORD);
        std::fs::write(folder.join(name), bytes).expect("the file is written");
    }
}
