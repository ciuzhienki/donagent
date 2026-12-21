#![forbid(unsafe_code)]

use anyhow::{Context, Result, ensure};

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().context("usage: syndic-check <event.json>")?;
    ensure!(args.next().is_none(), "usage: syndic-check <event.json>");
    syndic_check::check_file(path.as_ref())?;
    println!("Submission passed");
    Ok(())
}
