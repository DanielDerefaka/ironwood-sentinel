//! ironwood-check: readiness checks for Zcash endpoints in the Ironwood era.
//!
//! Usage:
//!   ironwood-check endpoint zec.rocks:443
//!   ironwood-check endpoint https://example-lightwalletd.com --json

use clap::{Parser, Subcommand};
use sentinel_checks::{endpoint, Report, Status};

#[derive(Parser)]
#[command(name = "ironwood-check", version, about = "Ironwood readiness checks for Zcash infrastructure")]
struct Args {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run read-only checks against a lightwalletd / Zaino endpoint.
    Endpoint {
        /// host:port (port defaults to 443)
        target: String,
        /// Emit the report as JSON instead of a table.
        #[arg(long)]
        json: bool,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    match args.cmd {
        Cmd::Endpoint { target, json } => {
            let results = endpoint::run_all(&target).await;
            let report = Report {
                target: target.clone(),
                ran_at: time::OffsetDateTime::now_utc()
                    .format(&time::format_description::well_known::Rfc3339)?,
                results,
            };

            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print_table(&report);
            }

            if report.has_failures() {
                std::process::exit(1);
            }
        }
    }
    Ok(())
}

fn print_table(report: &Report) {
    println!("Ironwood readiness: {}%  ({})", report.readiness_pct(), report.target);
    println!();
    for r in &report.results {
        let tag = match r.status {
            Status::Pass => "PASS",
            Status::Warn => "WARN",
            Status::Fail => "FAIL",
            Status::Skip => "SKIP",
        };
        println!("{tag:<5} {:<45} {}", r.title, r.detail);
    }
}
