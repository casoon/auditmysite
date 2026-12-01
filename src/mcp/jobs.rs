//! Audit jobs of the MCP server (#1283).
//!
//! Each job is its own `auditmysite` process, so a hanging page, a Chrome
//! crash or an exit code cannot take the server down, and every job keeps its
//! own browser. The report is the canonical JSON the CLI writes (`-f json`);
//! the server never builds findings itself. Jobs live as directories in the
//! results directory (`job.json`, `report.json`, `stderr.log`), so results
//! survive a restart; a bounded semaphore limits how many browsers run at once.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Semaphore;

/// Most URLs one `urls` job accepts.
const MAX_URLS: usize = 5000;
/// Lines of the child's stderr kept in a failed job's `error`.
const STDERR_TAIL_LINES: usize = 12;

/// The modules `--modules` accepts.
const MODULES: [&str; 7] = [
    "a11y",
    "performance",
    "seo",
    "security",
    "mobile",
    "html-conform",
    "stack",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    Queued,
    Running,
    Succeeded,
    Failed,
}

impl Status {
    fn finished(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed)
    }
}

/// `job.json`: what was asked and how it went.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct JobRecord {
    pub(crate) id: String,
    pub(crate) status: Status,
    /// `url`, `sitemap` or `urls`.
    pub(crate) kind: String,
    /// The URL, the sitemap URL, or `N URLs`.
    pub(crate) target: String,
    pub(crate) created_unix_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) started_unix_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) finished_unix_ms: Option<u64>,
    /// Exit code of the audit process (0 pass, 2 verdict fail; the report exists either way).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
}

/// What a `run_audit` call asks for. Exactly one of `url`, `sitemap`, `urls`.
#[derive(Debug, Default)]
pub(crate) struct JobSpec {
    pub(crate) url: Option<String>,
    pub(crate) sitemap: Option<String>,
    pub(crate) urls: Vec<String>,
    pub(crate) max_pages: Option<usize>,
    pub(crate) modules: Vec<String>,
    pub(crate) performance_sample: Option<usize>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn http_url(raw: &str) -> Result<String> {
    let url = url::Url::parse(raw.trim()).with_context(|| format!("not a URL: {raw}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!("only http and https URLs can be audited: {raw}");
    }
    Ok(url.to_string())
}

/// Job ids are lowercase hex, digits and `-`; anything else never names a directory.
pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-')
}

impl JobSpec {
    /// The kind, the displayed target and the command line (after the program
    /// name) of this job; `report` is where the audit writes its JSON.
    fn command(&self, dir: &Path, report: &Path) -> Result<(String, String, Vec<String>)> {
        let given = usize::from(self.url.is_some())
            + usize::from(self.sitemap.is_some())
            + usize::from(!self.urls.is_empty());
        if given != 1 {
            bail!("give exactly one of `url`, `sitemap` or `urls`");
        }
        let mut args: Vec<String> = vec![
            "-f".into(),
            "json".into(),
            "-o".into(),
            report.display().to_string(),
            "--quiet".into(),
        ];
        let (kind, target, input): (&str, String, Vec<String>) = if let Some(url) = &self.url {
            let url = http_url(url)?;
            ("url", url.clone(), vec!["--".into(), url])
        } else if let Some(sitemap) = &self.sitemap {
            let sitemap = http_url(sitemap)?;
            (
                "sitemap",
                sitemap.clone(),
                vec![format!("--sitemap={sitemap}")],
            )
        } else {
            if self.urls.len() > MAX_URLS {
                bail!("at most {MAX_URLS} URLs per job");
            }
            let urls = self
                .urls
                .iter()
                .map(|u| http_url(u))
                .collect::<Result<Vec<_>>>()?;
            let file = dir.join("urls.txt");
            std::fs::write(&file, urls.join("\n")).context("writing the URL list")?;
            (
                "urls",
                format!("{} URLs", urls.len()),
                vec![format!("--url-file={}", file.display())],
            )
        };
        if let Some(max) = self.max_pages {
            args.push(format!("--max-pages={max}"));
        }
        if !self.modules.is_empty() {
            for module in &self.modules {
                if !MODULES.contains(&module.as_str()) {
                    bail!("unknown module `{module}`; one of {}", MODULES.join(", "));
                }
            }
            args.push(format!("--modules={}", self.modules.join(",")));
        }
        if let Some(n) = self.performance_sample {
            args.push(format!("--performance-sample={n}"));
        }
        args.extend(input);
        Ok((kind.to_string(), target, args))
    }
}

pub(crate) struct JobStore {
    dir: PathBuf,
    keep: usize,
    exe: PathBuf,
    permits: Arc<Semaphore>,
    seq: AtomicU64,
    /// The last report parsed, so paging through findings does not reparse it.
    cache: Mutex<Option<(String, Arc<Value>)>>,
}

fn write_record(dir: &Path, record: &JobRecord) -> Result<()> {
    let tmp = dir.join("job.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(record)?)?;
    std::fs::rename(&tmp, dir.join("job.json"))?;
    Ok(())
}

fn read_record(dir: &Path) -> Result<JobRecord> {
    let bytes = std::fs::read(dir.join("job.json")).context("unknown job")?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn stderr_tail(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(STDERR_TAIL_LINES)..].join("\n")
}

impl JobStore {
    /// Opens (and creates) the results directory; jobs a previous server left
    /// unfinished are marked failed, and old finished jobs beyond `keep` are removed.
    pub(crate) fn open(dir: PathBuf, jobs: usize, keep: usize) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let store = Arc::new(Self {
            dir,
            keep,
            exe: std::env::current_exe().context("locating the auditmysite binary")?,
            permits: Arc::new(Semaphore::new(jobs.max(1))),
            seq: AtomicU64::new(0),
            cache: Mutex::new(None),
        });
        for (_, mut record) in store.records() {
            if !record.status.finished() {
                record.status = Status::Failed;
                record.error = Some("the MCP server stopped before this job finished".into());
                record.finished_unix_ms = Some(now_ms());
                let _ = write_record(&store.dir.join(&record.id), &record);
            }
        }
        store.prune();
        Ok(store)
    }

    fn records(&self) -> Vec<(PathBuf, JobRecord)> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut records: Vec<(PathBuf, JobRecord)> = entries
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                read_record(&path).ok().map(|r| (path, r))
            })
            .collect();
        records.sort_by_key(|(_, r)| r.created_unix_ms);
        records
    }

    /// Removes the oldest finished jobs beyond `keep`.
    fn prune(&self) {
        let finished: Vec<_> = self
            .records()
            .into_iter()
            .filter(|(_, r)| r.status.finished())
            .collect();
        for (path, _) in finished
            .iter()
            .take(finished.len().saturating_sub(self.keep))
        {
            let _ = std::fs::remove_dir_all(path);
        }
    }

    /// Queues a job and returns its record at once; the audit runs in the background.
    pub(crate) fn submit(self: &Arc<Self>, spec: &JobSpec) -> Result<JobRecord> {
        let id = format!(
            "{:x}-{}",
            now_ms(),
            self.seq.fetch_add(1, Ordering::Relaxed)
        );
        let dir = self.dir.join(&id);
        std::fs::create_dir_all(&dir)?;
        let report = dir.join("report.json");
        let (kind, target, args) = match spec.command(&dir, &report) {
            Ok(command) => command,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        };
        let record = JobRecord {
            id: id.clone(),
            status: Status::Queued,
            kind,
            target,
            created_unix_ms: now_ms(),
            started_unix_ms: None,
            finished_unix_ms: None,
            exit_code: None,
            error: None,
        };
        write_record(&dir, &record)?;
        let store = Arc::clone(self);
        let queued = record.clone();
        tokio::spawn(async move { store.run(queued, dir, report, args).await });
        Ok(record)
    }

    async fn run(
        self: Arc<Self>,
        mut record: JobRecord,
        dir: PathBuf,
        report: PathBuf,
        args: Vec<String>,
    ) {
        let Ok(_permit) = Arc::clone(&self.permits).acquire_owned().await else {
            return;
        };
        record.status = Status::Running;
        record.started_unix_ms = Some(now_ms());
        let _ = write_record(&dir, &record);

        let stderr_path = dir.join("stderr.log");
        let outcome = async {
            let stderr = std::fs::File::create(&stderr_path)?;
            let status = tokio::process::Command::new(&self.exe)
                .args(&args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(stderr)
                .kill_on_drop(true)
                .status()
                .await?;
            anyhow::Ok(status.code())
        }
        .await;

        record.finished_unix_ms = Some(now_ms());
        match outcome {
            Ok(code) => {
                record.exit_code = code;
                // A failing verdict exits non-zero but still writes the report.
                let readable = std::fs::read(&report)
                    .ok()
                    .is_some_and(|b| serde_json::from_slice::<Value>(&b).is_ok());
                if readable {
                    record.status = Status::Succeeded;
                } else {
                    record.status = Status::Failed;
                    record.error = Some(format!(
                        "the audit ended without a report (exit code {}):\n{}",
                        code.map_or("none".into(), |c| c.to_string()),
                        stderr_tail(&stderr_path)
                    ));
                }
            }
            Err(e) => {
                record.status = Status::Failed;
                record.error = Some(format!("the audit process did not run: {e:#}"));
            }
        }
        let _ = write_record(&dir, &record);
        self.prune();
    }

    /// The record of a job; `Err` for an unknown or malformed id.
    pub(crate) fn status(&self, id: &str) -> Result<JobRecord> {
        if !valid_id(id) {
            bail!("unknown job `{id}`");
        }
        read_record(&self.dir.join(id)).with_context(|| format!("unknown job `{id}`"))
    }

    /// The parsed report of a succeeded job.
    pub(crate) fn report(&self, id: &str) -> Result<Arc<Value>> {
        let record = self.status(id)?;
        match record.status {
            Status::Succeeded => {}
            Status::Failed => bail!(
                "job `{id}` failed: {}",
                record.error.as_deref().unwrap_or("no report")
            ),
            Status::Queued | Status::Running => {
                bail!(
                    "job `{id}` is {:?}; poll get_audit_status until it succeeded",
                    record.status
                )
            }
        }
        if let Some((cached, report)) = self.cache.lock().expect("cache lock").as_ref() {
            if cached == id {
                return Ok(Arc::clone(report));
            }
        }
        let bytes = std::fs::read(self.dir.join(id).join("report.json"))
            .with_context(|| format!("the report of job `{id}` is gone"))?;
        let report: Arc<Value> = Arc::new(serde_json::from_slice(&bytes)?);
        *self.cache.lock().expect("cache lock") = Some((id.to_string(), Arc::clone(&report)));
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec_url(url: &str) -> JobSpec {
        JobSpec {
            url: Some(url.into()),
            ..Default::default()
        }
    }

    #[test]
    fn exactly_one_target_is_required() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("r.json");
        assert!(JobSpec::default().command(dir.path(), &report).is_err());
        let both = JobSpec {
            url: Some("https://example.com".into()),
            sitemap: Some("https://example.com/sitemap.xml".into()),
            ..Default::default()
        };
        assert!(both.command(dir.path(), &report).is_err());
    }

    #[test]
    fn only_http_urls_and_no_option_injection() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("r.json");
        assert!(spec_url("file:///etc/passwd")
            .command(dir.path(), &report)
            .is_err());
        assert!(spec_url("--output=/tmp/x")
            .command(dir.path(), &report)
            .is_err());
        let (kind, target, args) = spec_url("https://example.com")
            .command(dir.path(), &report)
            .unwrap();
        assert_eq!(
            (kind.as_str(), target.as_str()),
            ("url", "https://example.com/")
        );
        // The URL follows `--`, so it can never be read as an option.
        assert_eq!(&args[args.len() - 2..], ["--", "https://example.com/"]);
    }

    #[test]
    fn options_become_arguments_and_unknown_modules_fail() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("r.json");
        let spec = JobSpec {
            sitemap: Some("https://example.com/sitemap.xml".into()),
            max_pages: Some(20),
            modules: vec!["a11y".into(), "seo".into()],
            performance_sample: Some(1),
            ..Default::default()
        };
        let (kind, _, args) = spec.command(dir.path(), &report).unwrap();
        assert_eq!(kind, "sitemap");
        for expected in [
            "--max-pages=20",
            "--modules=a11y,seo",
            "--performance-sample=1",
            "--sitemap=https://example.com/sitemap.xml",
        ] {
            assert!(args.iter().any(|a| a == expected), "{expected} in {args:?}");
        }
        let bad = JobSpec {
            modules: vec!["rm -rf".into()],
            ..spec_url("https://example.com")
        };
        assert!(bad.command(dir.path(), &report).is_err());
    }

    #[test]
    fn a_url_list_is_written_to_the_job_directory() {
        let dir = tempfile::tempdir().unwrap();
        let spec = JobSpec {
            urls: vec![
                "https://example.com/a".into(),
                "https://example.com/b".into(),
            ],
            ..Default::default()
        };
        let (kind, target, args) = spec
            .command(dir.path(), &dir.path().join("r.json"))
            .unwrap();
        assert_eq!((kind.as_str(), target.as_str()), ("urls", "2 URLs"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("urls.txt")).unwrap(),
            "https://example.com/a\nhttps://example.com/b"
        );
        assert!(args.iter().any(|a| a.starts_with("--url-file=")));
    }

    #[test]
    fn job_ids_cannot_leave_the_results_directory() {
        assert!(valid_id("19ab3f-0"));
        for bad in ["", "../x", "a/b", "A", "x y", &"1".repeat(41)] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[tokio::test]
    async fn restart_fails_unfinished_jobs_and_prune_keeps_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        let record = |id: &str, status, created| JobRecord {
            id: id.into(),
            status,
            kind: "url".into(),
            target: "https://example.com/".into(),
            created_unix_ms: created,
            started_unix_ms: None,
            finished_unix_ms: None,
            exit_code: None,
            error: None,
        };
        for (id, status, created) in [
            ("a-0", Status::Succeeded, 1),
            ("b-0", Status::Succeeded, 2),
            ("c-0", Status::Running, 3),
        ] {
            let job = dir.path().join(id);
            std::fs::create_dir_all(&job).unwrap();
            write_record(&job, &record(id, status, created)).unwrap();
        }
        let store = JobStore::open(dir.path().to_path_buf(), 1, 2).unwrap();
        assert!(
            store.status("a-0").is_err(),
            "oldest finished job is pruned"
        );
        assert_eq!(store.status("b-0").unwrap().status, Status::Succeeded);
        let interrupted = store.status("c-0").unwrap();
        assert_eq!(interrupted.status, Status::Failed);
        assert!(interrupted.error.unwrap().contains("stopped"));
        drop(store);
    }
}
