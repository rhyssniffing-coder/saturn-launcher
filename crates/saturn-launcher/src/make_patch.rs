//! Build a delta between two launcher binaries for the self-updater.
//!
//! `cargo run --release -p saturn-launcher --bin saturn-patch -- old.exe new.exe out.bsdiff`
//!
//! Upload the result to the release as `Saturn-patch-<old version>-<arch>.bsdiff`:
//! launchers running that old version then download only the patch.

use flate2::Compression;
use flate2::write::GzEncoder;
use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        eprintln!("usage: saturn-patch <old.exe> <new.exe> <out.bsdiff>");
        std::process::exit(2);
    }
    let old = std::fs::read(&args[1])?;
    let new = std::fs::read(&args[2])?;
    // The bsdiff output is raw streams; gzip makes identical regions vanish.
    let mut out = GzEncoder::new(std::fs::File::create(&args[3])?, Compression::best());
    bsdiff::diff(&old, &new, &mut out)?;
    out.flush()?;
    let patch = std::fs::metadata(&args[3])?.len();
    println!(
        "patch {} -> {}: {} bytes ({:.2}% of the new binary)",
        args[1],
        args[2],
        patch,
        patch as f64 * 100.0 / new.len() as f64
    );
    Ok(())
}