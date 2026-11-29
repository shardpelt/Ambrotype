// SPDX-License-Identifier: GPL-3.0-or-later
//! `amb safety`: checksums that catch silent corruption, a backup check,
//! where the space goes, and a copy of the catalogue (`amb_library::safety`).
//! Exit code 1 when anything is damaged, missing or different.

use amb_library::safety::{self, VerifyOptions};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use crate::organise::{Options, open_catalog};
use crate::print_json;

pub(crate) fn safety(args: &[&str], options: &Options, json: bool) -> Result<(), String> {
    let cat = open_catalog(options)?;
    let dirs = |a: &[&str]| -> Result<Vec<PathBuf>, String> {
        a.iter()
            .map(|d| std::path::absolute(d).map_err(|e| format!("{d}: {e}")))
            .collect()
    };
    let stop = AtomicBool::new(false);
    match args {
        ["verify", folders @ ..] => {
            let only_older_than_days = match options.get("--older-than") {
                Some(d) => d.parse().map_err(|_| format!("--older-than {d}: days"))?,
                None => 0,
            };
            let opts = VerifyOptions {
                folders: dirs(folders)?,
                only_older_than_days,
            };
            let line =
                crate::progress::line(json, |done, total| format!("Checking… {done} of {total}"));
            let r = safety::verify(&cat, &opts, &line, &stop)?;
            if json {
                print_json(&serde_json::to_value(&r).map_err(|e| e.to_string())?)?;
            } else {
                println!(
                    "{} checked ({} new, {} changed), {} damaged, {} missing{}{}",
                    r.checked,
                    r.new,
                    r.changed,
                    r.damaged.len(),
                    r.missing.len(),
                    if r.skipped > 0 {
                        format!(", {} checked lately", r.skipped)
                    } else {
                        String::new()
                    },
                    if r.offline > 0 {
                        format!(", {} on drives not plugged in", r.offline)
                    } else {
                        String::new()
                    },
                );
                list("damaged", &r.damaged);
                list("missing", &r.missing);
            }
            bad(r.damaged.len() + r.missing.len(), "damaged or missing")
        }
        ["backup-check", root, folders @ ..] => {
            let line =
                crate::progress::line(json, |done, total| format!("Comparing… {done} of {total}"));
            let r = safety::check_backup(
                &cat,
                &dirs(folders)?,
                std::path::Path::new(root),
                &line,
                &stop,
            )?;
            if json {
                print_json(&serde_json::to_value(&r).map_err(|e| e.to_string())?)?;
            } else {
                println!(
                    "{} in the backup, {} missing, {} different{}",
                    r.found,
                    r.missing.len(),
                    r.different.len(),
                    if r.offline > 0 {
                        format!(", {} on drives not plugged in", r.offline)
                    } else {
                        String::new()
                    },
                );
                list("missing from the backup", &r.missing);
                list("different in the backup", &r.different);
            }
            bad(r.missing.len() + r.different.len(), "missing or different")
        }
        ["space"] => {
            let r = safety::space(&cat);
            if json {
                return print_json(&serde_json::to_value(&r).map_err(|e| e.to_string())?);
            }
            for (title, rows) in [
                ("By folder", &r.by_folder),
                ("By year", &r.by_year),
                ("By camera", &r.by_camera),
            ] {
                println!("{title}");
                for (name, bytes, photos) in rows.iter().take(20) {
                    println!("  {:>9}  {photos:>6} photos  {name}", size(*bytes));
                }
            }
            Ok(())
        }
        ["backup-catalogue"] => {
            let path = safety::backup_catalogue(&cat)?;
            if json {
                return print_json(&serde_json::json!({ "backup": path }));
            }
            println!("{}", path.display());
            Ok(())
        }
        _ => Err(
            "amb safety verify [DIR…] | backup-check BACKUP_ROOT [DIR…] | space | backup-catalogue"
                .into(),
        ),
    }
}

fn list(title: &str, paths: &[PathBuf]) {
    for p in paths {
        println!("{title}: {}", p.display());
    }
}

/// Exit code 1 (the error line) when `n` photos need a look.
fn bad(n: usize, what: &str) -> Result<(), String> {
    if n == 0 {
        Ok(())
    } else {
        Err(format!("{n} {what}"))
    }
}

fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}
