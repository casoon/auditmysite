//! MCP server for agents (`auditmysite mcp`, #1283).
//!
//! Five tools over stdio: `run_audit` starts an audit and returns a job id,
//! `get_audit_status` polls it, `get_summary`, `get_pages` and `get_findings`
//! read the finished JSON report, paginated and filtered. The engine decides;
//! the server only starts audits and reads the canonical report, it changes
//! no finding and no severity. Behind the Cargo feature `mcp`.

mod jobs;
mod query;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler, ServiceExt};
use schemars::JsonSchema;
use serde::Deserialize;

use jobs::{JobSpec, JobStore};
use query::FindingFilter;

/// Settings of `auditmysite mcp`.
#[derive(Debug, Clone)]
pub struct McpOptions {
    /// Where job results live; the user cache directory when `None`.
    pub results_dir: Option<PathBuf>,
    /// How many audits run at the same time.
    pub jobs: usize,
    /// How many finished jobs are kept.
    pub keep: usize,
}

fn default_results_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("auditmysite")
        .join("mcp")
}

/// Serves MCP over stdio until the client disconnects.
pub async fn serve(options: McpOptions) -> Result<()> {
    let dir = options.results_dir.unwrap_or_else(default_results_dir);
    let store = JobStore::open(dir, options.jobs, options.keep)?;
    let service = AuditServer::new(store)
        .serve(rmcp::transport::stdio())
        .await?;
    service.waiting().await?;
    Ok(())
}

#[derive(Clone)]
struct AuditServer {
    store: Arc<JobStore>,
    tool_router: ToolRouter<Self>,
}

impl AuditServer {
    fn new(store: Arc<JobStore>) -> Self {
        Self {
            store,
            tool_router: Self::tool_router(),
        }
    }
}

fn invalid(e: impl std::fmt::Display) -> ErrorData {
    ErrorData::invalid_params(format!("{e:#}"), None)
}

fn json_text(value: &serde_json::Value) -> Result<String, ErrorData> {
    serde_json::to_string(value).map_err(|e| ErrorData::internal_error(e.to_string(), None))
}

/// Arguments of `run_audit`. Give exactly one of `url`, `sitemap` or `urls`.
#[derive(Debug, Deserialize, JsonSchema)]
struct RunAuditParams {
    /// One page to audit in depth.
    url: Option<String>,
    /// Sitemap URL: a batch audit of its pages.
    sitemap: Option<String>,
    /// An explicit list of page URLs: a batch audit.
    urls: Option<Vec<String>>,
    /// Batch only: audit at most this many pages.
    max_pages: Option<usize>,
    /// Modules to run: a11y, performance, seo, security, mobile, html-conform,
    /// stack. Default: all (a11y is always part of an audit).
    modules: Option<Vec<String>>,
    /// Batch only: measure performance on at most this many pages per URL
    /// template and audit the others without it (faster, less exact).
    performance_sample: Option<usize>,
}

/// Arguments naming a job.
#[derive(Debug, Deserialize, JsonSchema)]
struct JobParams {
    /// The job id `run_audit` returned.
    job_id: String,
}

/// Arguments of `get_pages`.
#[derive(Debug, Deserialize, JsonSchema)]
struct PagesParams {
    /// The job id `run_audit` returned.
    job_id: String,
    /// Skip this many pages (default 0); continue with `next_offset`.
    offset: Option<usize>,
    /// Page size (default 50, at most 200).
    limit: Option<usize>,
}

/// Arguments of `get_findings`. Every given filter must match.
#[derive(Debug, Deserialize, JsonSchema)]
struct FindingsParams {
    /// The job id `run_audit` returned.
    job_id: String,
    /// Module: accessibility, seo, security, mobile, performance, ...
    module: Option<String>,
    /// Severity: critical, high, medium, low or info.
    severity: Option<String>,
    /// Rule id or a prefix of it, e.g. `contrast/` or `seo.meta.title`.
    rule_id: Option<String>,
    /// Only pages whose URL contains this text.
    url: Option<String>,
    /// Skip this many findings (default 0); continue with `next_offset`.
    offset: Option<usize>,
    /// Page size (default 50, at most 200).
    limit: Option<usize>,
}

#[tool_router]
impl AuditServer {
    /// Starts an audit of one URL, a sitemap or a URL list. Returns a job id at
    /// once; an audit takes seconds (one page) to many minutes (a sitemap), so
    /// poll `get_audit_status` until it is `succeeded`.
    #[tool]
    async fn run_audit(
        &self,
        Parameters(params): Parameters<RunAuditParams>,
    ) -> Result<String, ErrorData> {
        let spec = JobSpec {
            url: params.url,
            sitemap: params.sitemap,
            urls: params.urls.unwrap_or_default(),
            max_pages: params.max_pages,
            modules: params.modules.unwrap_or_default(),
            performance_sample: params.performance_sample,
        };
        let record = self.store.submit(&spec).map_err(invalid)?;
        json_text(&serde_json::json!({
            "job_id": record.id,
            "status": record.status,
            "next": "Poll get_audit_status with this job_id until the status is succeeded or failed."
        }))
    }

    /// Status of an audit job: queued, running, succeeded or failed (with the
    /// reason). Once succeeded, call `get_summary` first.
    #[tool]
    async fn get_audit_status(
        &self,
        Parameters(params): Parameters<JobParams>,
    ) -> Result<String, ErrorData> {
        let record = self.store.status(&params.job_id).map_err(invalid)?;
        json_text(&serde_json::to_value(&record).map_err(invalid)?)
    }

    /// Verdict, scores, finding counts by severity and the most frequent rules
    /// of a finished audit. Call this first; then `get_pages` or `get_findings`.
    #[tool]
    async fn get_summary(
        &self,
        Parameters(params): Parameters<JobParams>,
    ) -> Result<String, ErrorData> {
        let report = self.store.report(&params.job_id).map_err(invalid)?;
        json_text(&query::summary(&report))
    }

    /// The audited pages with their module scores, paginated.
    #[tool]
    async fn get_pages(
        &self,
        Parameters(params): Parameters<PagesParams>,
    ) -> Result<String, ErrorData> {
        let report = self.store.report(&params.job_id).map_err(invalid)?;
        json_text(&query::pages(
            &report,
            params.offset.unwrap_or(0),
            params.limit,
        ))
    }

    /// Findings of a finished audit, most severe first, filtered by module,
    /// severity, rule id or URL and paginated.
    #[tool]
    async fn get_findings(
        &self,
        Parameters(params): Parameters<FindingsParams>,
    ) -> Result<String, ErrorData> {
        let report = self.store.report(&params.job_id).map_err(invalid)?;
        let filter = FindingFilter {
            module: params.module,
            severity: params.severity,
            rule_id: params.rule_id,
            url: params.url,
        };
        json_text(&query::findings(
            &report,
            &filter,
            params.offset.unwrap_or(0),
            params.limit,
        ))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for AuditServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "auditmysite",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(
                "Accessibility, SEO, security and performance audits. Start with run_audit, \
                 poll get_audit_status, then read get_summary before get_pages or get_findings. \
                 The findings are the audit engine's; do not change severities.",
            )
    }
}
