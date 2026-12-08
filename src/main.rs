#![forbid(unsafe_code)]
//! SigmaOS-upgrade-legacy — legacy upgrade planning CLI.
//!
//! Commands:
//!   channel <from> <to>          upgrade channel (direct|migration|clean)
//!   upgradeable <ver>            is version new enough to upgrade?
//!   plan <from> <to> [--home DIR] [--apply|--validate]
//!                                build MigrationPlan; default prints
//!                                steps, --validate dry-runs,
//!                                --apply executes against --home
//!                                (default $HOME)

use sigmaos_upgrade_legacy::compat::{channel_for, is_upgradeable, Version, CURRENT};
use sigmaos_upgrade_legacy::migration::plan;
use std::path::PathBuf;
use std::process::ExitCode;

fn ver(s: &str) -> Result<Version, String> {
    Version::parse(s).map_err(|e| e.to_string())
}

fn home_arg(args: &[String]) -> PathBuf {
    if let Some(i) = args.iter().position(|a| a == "--home") {
        if let Some(v) = args.get(i + 1) {
            return PathBuf::from(v);
        }
    }
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: upgrade-legacy channel|upgradeable|plan ...");
        return ExitCode::from(2);
    }
    let fail = |e: String| {
        eprintln!("error: {e}");
        ExitCode::FAILURE
    };
    match args[0].as_str() {
        "channel" => {
            if args.len() < 3 {
                eprintln!("usage: upgrade-legacy channel <from> <to>");
                return ExitCode::from(2);
            }
            let (Ok(from), Ok(to)) = (ver(&args[1]), ver(&args[2])) else {
                return fail("bad version".into());
            };
            match channel_for(from, to) {
                Ok(c) => {
                    println!("{:?}", c);
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e.to_string()),
            }
        }
        "upgradeable" => match ver(&args[1]) {
            Ok(v) => {
                println!(
                    "{} upgradeable={} current={}",
                    v,
                    is_upgradeable(v),
                    CURRENT
                );
                ExitCode::SUCCESS
            }
            Err(e) => fail(e.to_string()),
        },
        "plan" => {
            if args.len() < 3 {
                eprintln!(
                    "usage: upgrade-legacy plan <from> <to> [--home DIR] [--apply|--validate]"
                );
                return ExitCode::from(2);
            }
            let (Ok(from), Ok(to)) = (ver(&args[1]), ver(&args[2])) else {
                return fail("bad version".into());
            };
            let home = home_arg(&args);
            let p = match plan(from, to, &home) {
                Ok(p) => p,
                Err(e) => return fail(e.to_string()),
            };
            println!("plan {} -> {} steps={}", p.from, p.to, p.len());
            for s in &p.steps {
                println!("  {}", s.describe());
            }
            if args.iter().any(|a| a == "--apply") {
                match p.apply() {
                    Ok(done) => {
                        for d in &done {
                            println!("applied: {d}");
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => fail(format!("apply failed: {e}")),
                }
            } else if args.iter().any(|a| a == "--validate") {
                match p.validate() {
                    Ok(()) => {
                        println!("validate OK");
                        ExitCode::SUCCESS
                    }
                    Err(e) => fail(format!("validate failed: {e}")),
                }
            } else {
                ExitCode::SUCCESS
            }
        }
        _ => {
            eprintln!("unknown command: {}", args[0]);
            ExitCode::from(2)
        }
    }
}
