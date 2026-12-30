use anyhow::{Context, Result};
use birdhub_preview::{inspect, render, Size};
use serde_json::json;
use std::{env, path::PathBuf, process::ExitCode, time::Instant};

fn main() -> Result<ExitCode> {
    let mut args = env::args_os().skip(1);
    let cache = PathBuf::from(
        args.next()
            .context("usage: birdhub-preview CACHE_DIR [--verify] FILE ...")?,
    );
    let mut files = args.peekable();
    let verify = files.peek().is_some_and(|s| s == "--verify");
    if verify {
        files.next();
    }
    anyhow::ensure!(files.peek().is_some(), "provide at least one file");
    let mut failed = false;
    for file in files {
        let path = PathBuf::from(file);
        let name = path.file_name().unwrap_or_default();
        let finished = matches!(
            path.extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase()
                .as_str(),
            "jpeg" | "jpg" | "png"
        );
        if !finished {
            match inspect(&path) {
                Ok(info) => println!("{}", json!({"file":name.to_string_lossy(),"raw":info})),
                Err(err) => {
                    eprintln!("{}: {err:#}", path.display());
                    failed = true;
                    continue;
                }
            }
        }
        let mut sizes = vec![Size::Strip, Size::Cover, Size::Annotate];
        if verify {
            sizes.push(Size::Detail);
            if !finished {
                sizes.push(Size::Develop);
            }
        }
        for size in sizes {
            let start = Instant::now();
            match render(&path, &cache, size) {
                Ok(p) => println!(
                    "{}",
                    json!({"file":name.to_string_lossy(),"size":size,"preview":p,"ms":start.elapsed().as_micros() as f64/1000.})
                ),
                Err(err) => {
                    eprintln!("{size:?}: {err:#}");
                    failed = true;
                }
            }
        }
    }
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
