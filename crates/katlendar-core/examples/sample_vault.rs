//! Makes the tests' made-up Obsidian vault, to try the app on:
//! `cargo run -p katlendar-core --example sample_vault -- <folder> [notes]`.
//! The folder must not exist yet; `notes` adds that many plain notes.

#[path = "../tests/support/sample_vault.rs"]
mod sample_vault;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(dir) = args.next().map(std::path::PathBuf::from) else {
        eprintln!("which folder?");
        std::process::exit(2);
    };
    if dir.exists() {
        eprintln!("{} is there already", dir.display());
        std::process::exit(2);
    }
    let more = args.next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut outside = dir.clone().into_os_string();
    outside.push(" - outside");
    sample_vault::make(&dir, Some(outside.as_ref()), more);
    println!(
        "{}: {} tasks",
        dir.display(),
        sample_vault::TASKS.len() + more.div_ceil(10)
    );
}
