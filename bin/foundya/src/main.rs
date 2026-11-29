//! The foundya service: `foundya serve`, `foundya check`.
//!
//! The binary only composes: it reads the one configuration file ([`foundya_config`]), builds the engines it names,
//! hands them to [`foundya_core::Searcher`] and serves [`foundya_server::router`] until `SIGINT` or `SIGTERM`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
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
}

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

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    // reqwest is built with `rustls-no-provider`: the process names the one provider, ring, before any client exists.
    if rustls::crypto::ring::default_provider()
        .install_default()
        .is_err()
    {
        bail!("a TLS crypto provider is already installed");
    }
    match cli.command {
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
            tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_new(&config.log)
                        .context("log: not a tracing filter")?,
                )
                .with_writer(std::io::stderr)
                .init();
            if rustls::crypto::ring::default_provider()
                .install_default()
                .is_err()
            {
                bail!("a TLS crypto provider is already installed");
            }
            let searcher = Arc::new(searcher(&config)?);
            let options = ServerOptions {
                public_url: Url::parse(&config.public_url).context("public_url")?,
                extra_hosts: config.allowed_hosts.clone(),
                auth: config.auth.clone(),
            };
            let app = router(searcher, &options)?;
            let listener = tokio::net::TcpListener::bind(config.listen)
                .await
                .with_context(|| format!("cannot listen on {}", config.listen))?;
            let addr: SocketAddr = listener.local_addr()?;
            tracing::info!(%addr, instance = %config.instance, engines = config.engines.len(), "foundya is serving");
            cratestack::axum::serve(listener, app)
                .with_graceful_shutdown(shutdown())
                .await?;
            Ok(())
        }
    }
}
