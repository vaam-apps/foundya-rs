//! The foundya service: `foundya serve`, `foundya check`.
//!
//! The binary only composes: it reads the one configuration file ([`foundya_config`]), builds the engines it names,
//! hands them to [`foundya_core::Searcher`] and serves [`foundya_server::router`] until `SIGINT` or `SIGTERM`, with the
//! telemetry of [`foundya_telemetry::install`].

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use foundya_config::{Config, EngineConfig};
use foundya_core::{EngineSlot, Searcher, Settings};
use foundya_ports::Engine;
use foundya_server::{ServerOptions, router};
use url::Url;

/// The default place of the configuration file.
const DEFAULT_CONFIG: &str = "/etc/foundya/config.yaml";

#[derive(Parser)]
#[command(name = "foundya", version, about = "A metasearch service: fans a query out to engines, merges, reranks on demand, speaks MCP.", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Serve the MCP endpoint and the REST procedure.
    Serve {
        /// The configuration file.
        #[arg(long, short, default_value = DEFAULT_CONFIG)]
        config: PathBuf,
    },
    /// Read and validate the configuration, then exit: 0 when it is usable.
    Check {
        /// The configuration file.
        #[arg(long, short, default_value = DEFAULT_CONFIG)]
        config: PathBuf,
    },
    /// Read a PDF from the standard input: what `serve` starts for each PDF, under fixed limits.
    #[command(name = READ_PDF, hide = true)]
    ReadPdf {
        /// The page to begin at.
        from_page: u32,
        /// The most characters of text.
        max_chars: usize,
    },
}

/// The subcommand of the child process that reads a PDF.
const READ_PDF: &str = "read-pdf";

fn load(path: &PathBuf) -> Result<Config> {
    let yaml =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    Config::parse(&yaml, &|name| std::env::var(name).ok()).map_err(Into::into)
}

fn build_engines(config: &Config) -> Result<Vec<EngineSlot>> {
    let client =
        foundya_http::client(foundya_http::USER_AGENT).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut slots = Vec::new();
    for engine in &config.engines {
        let slot = match engine {
            EngineConfig::Brave {
                id,
                api_key,
                weight,
            } => {
                let mut cfg = foundya_engine_brave::BraveConfig::new(api_key.clone())
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                cfg.id = id.clone();
                cfg.timeout = config.limits.engine_timeout;
                (
                    Arc::new(foundya_engine_brave::BraveEngine::new(cfg, client.clone()))
                        as Arc<dyn Engine>,
                    *weight,
                )
            }
            EngineConfig::Wikipedia {
                id,
                language,
                weight,
            } => {
                let mut cfg = foundya_engine_wikipedia::WikipediaConfig::new(language)
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                cfg.id = id.clone();
                cfg.timeout = config.limits.engine_timeout;
                (
                    Arc::new(foundya_engine_wikipedia::WikipediaEngine::new(
                        cfg,
                        client.clone(),
                    )) as Arc<dyn Engine>,
                    *weight,
                )
            }
        };
        slots.push(EngineSlot {
            engine: slot.0,
            weight: slot.1,
        });
    }
    Ok(slots)
}

fn searcher(config: &Config) -> Result<Searcher> {
    let mut settings = Settings::new(config.instance.clone());
    settings.engine_timeout = config.limits.engine_timeout;
    settings.deadline = config.limits.deadline;
    settings.max_results = config.limits.max_results;
    settings.max_hops = config.limits.max_hops;
    Ok(Searcher::new(build_engines(config)?, None, settings))
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { () = ctrl_c => {}, () = term => {} }
}

fn main() -> Result<()> {
    let command = Cli::parse().command;
    // Before any thread, key or connection exists: the child sets its limits first.
    if let Command::ReadPdf {
        from_page,
        max_chars,
    } = command
    {
        return foundya_pdf::run_child(from_page, max_chars).map_err(Into::into);
    }
    tokio::runtime::Runtime::new()?.block_on(run(command))
}

async fn run(command: Command) -> Result<()> {
    // reqwest is built with `rustls-no-provider`: the process names the one provider, ring, before any client exists.
    // An `Err` only says a provider is already installed, which is fine; it is never propagated.
    let _ = rustls::crypto::ring::default_provider().install_default();
    match command {
        Command::ReadPdf { .. } => Ok(()),
        Command::Check { config } => {
            let config = load(&config)?;
            searcher(&config)?;
            println!(
                "ok: instance {}, {} engine(s)",
                config.instance,
                config.engines.len()
            );
            Ok(())
        }
        Command::Serve { config } => {
            let config = load(&config)?;
            let telemetry = foundya_telemetry::install(
                &config.log,
                &config.telemetry,
                config.instance.as_str(),
            )?;
            let searcher = Arc::new(searcher(&config)?);
            let options = ServerOptions {
                public_url: Url::parse(&config.public_url).context("public_url")?,
                extra_hosts: config.allowed_hosts.clone(),
                caller: config.telemetry.caller.clone(),
                catalog: config.catalog.clone(),
                fetch: config.fetch.clone(),
                pdf: Some(Arc::new(foundya_pdf::ChildReader::new(
                    std::env::current_exe().context("this program's own path")?,
                    vec![READ_PDF.to_owned()],
                ))),
            };
            let app = router(searcher, &options)?;
            let listener = tokio::net::TcpListener::bind(config.listen)
                .await
                .with_context(|| format!("cannot listen on {}", config.listen))?;
            let addr: SocketAddr = listener.local_addr()?;
            tracing::info!(%addr, instance = %config.instance, engines = config.engines.len(), exporting = telemetry.exporting(), "foundya is serving");
            tracing::warn!(
                "foundya authenticates no one: only trusted callers may reach this listener (docs/security.md)"
            );
            let served = cratestack::axum::serve(listener, app)
                .with_graceful_shutdown(shutdown())
                .await;
            telemetry.shutdown(Duration::from_secs(5)).await;
            served?;
            Ok(())
        }
    }
}
