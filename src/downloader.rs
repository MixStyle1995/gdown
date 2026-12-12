use std::collections::BTreeMap;
use std::fs::File;
use std::future::Future;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use reqwest::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use reqwest::{redirect, Client, Response, Url};

use crate::parse;
use crate::types::{DownloadOptions, DownloadResult, ProgressInfo};

const ENDPOINT: &str = "https://drive.google.com/uc";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";
const CANCEL_POLL: Duration = Duration::from_millis(100);
const MEGABYTE: f64 = 1024.0 * 1024.0;

type ProgressCallback = Arc<dyn Fn(&ProgressInfo) + Send + Sync>;
type CompletionCallback = Arc<dyn Fn(&DownloadResult) + Send + Sync>;

#[derive(Default)]
struct Progress {
    current: ProgressInfo,
    files: BTreeMap<i32, ProgressInfo>,
}

impl Progress {
    fn slot(&mut self, index: usize, total: usize) -> &mut ProgressInfo {
        if total == 1 {
            &mut self.current
        } else {
            self.files.entry(index as i32).or_default()
        }
    }
}

#[derive(Clone, Copy)]
struct Task {
    index: usize,
    total: usize,
}

struct ActiveGuard<'a>(&'a AtomicUsize);

impl<'a> ActiveGuard<'a> {
    fn new(counter: &'a AtomicUsize) -> Self {
        counter.fetch_add(1, Ordering::SeqCst);
        Self(counter)
    }
}

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn describe(error: reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

fn attachment_name(response: &Response) -> Option<String> {
    response
        .headers()
        .get(CONTENT_DISPOSITION)
        .and_then(|value| parse::filename_from_disposition(value.as_bytes()))
}

fn is_html(response: &Response) -> bool {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/html"))
}

fn build_client(options: &DownloadOptions) -> Result<Client, String> {
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .cookie_store(true)
        .redirect(redirect::Policy::limited(20))
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(60))
        .tls_danger_accept_invalid_certs(!options.verify_tls)
        .tls_danger_accept_invalid_hostnames(!options.verify_tls);
    if !options.use_http2 {
        builder = builder.http1_only();
    }
    builder.build().map_err(describe)
}

pub struct Downloader {
    endpoint: String,
    cancelled: AtomicBool,
    active: AtomicUsize,
    progress: Mutex<Progress>,
    progress_callback: Mutex<Option<ProgressCallback>>,
    completion_callback: Mutex<Option<CompletionCallback>>,
}

impl Default for Downloader {
    fn default() -> Self {
        Self::with_endpoint(ENDPOINT)
    }
}

impl Downloader {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn with_endpoint(endpoint: &str) -> Self {
        Self {
            endpoint: endpoint.to_owned(),
            cancelled: AtomicBool::new(false),
            active: AtomicUsize::new(0),
            progress: Mutex::default(),
            progress_callback: Mutex::default(),
            completion_callback: Mutex::default(),
        }
    }

    pub fn set_progress_callback(&self, callback: impl Fn(&ProgressInfo) + Send + Sync + 'static) {
        *lock(&self.progress_callback) = Some(Arc::new(callback));
    }

    pub fn set_completion_callback(
        &self,
        callback: impl Fn(&DownloadResult) + Send + Sync + 'static,
    ) {
        *lock(&self.completion_callback) = Some(Arc::new(callback));
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_downloading(&self) -> bool {
        self.active.load(Ordering::SeqCst) > 0
    }

    pub fn progress_info(&self) -> ProgressInfo {
        lock(&self.progress).current.clone()
    }

    pub fn file_progress_info(&self, file_index: i32) -> ProgressInfo {
        lock(&self.progress)
            .files
            .get(&file_index)
            .cloned()
            .unwrap_or_default()
    }

    pub fn download_file(&self, id_or_url: &str, options: &DownloadOptions) -> DownloadResult {
        match parse::extract_file_id(id_or_url) {
            Some(id) => self.download_single(&id, Task { index: 1, total: 1 }, options),
            None => DownloadResult::failed("Invalid file ID or URL"),
        }
    }

    pub fn download_files<S: AsRef<str> + Sync>(
        &self,
        ids_or_urls: &[S],
        options: &DownloadOptions,
    ) -> Vec<DownloadResult> {
        let total = ids_or_urls.len();
        let results = Mutex::new(vec![DownloadResult::default(); total]);
        let next = AtomicUsize::new(0);
        let workers = options.max_concurrent.max(1).min(total);

        thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    let position = next.fetch_add(1, Ordering::SeqCst);
                    let Some(input) = ids_or_urls.get(position) else {
                        break;
                    };
                    let result = match parse::extract_file_id(input.as_ref()) {
                        Some(id) => {
                            let task = Task {
                                index: position + 1,
                                total,
                            };
                            let result = self.download_single(&id, task, options);
                            let callback = lock(&self.completion_callback).clone();
                            if let Some(callback) = callback {
                                callback(&result);
                            }
                            result
                        }
                        None => DownloadResult::failed("Invalid file ID or URL"),
                    };
                    lock(&results)[position] = result;
                });
            }
        });

        results
            .into_inner()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn download_single(&self, id: &str, task: Task, options: &DownloadOptions) -> DownloadResult {
        if self.cancelled.load(Ordering::SeqCst) {
            return DownloadResult::failed("Cancelled");
        }
        let _active = ActiveGuard::new(&self.active);

        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => return DownloadResult::failed(error.to_string()),
        };

        runtime
            .block_on(self.run(id, task, options))
            .unwrap_or_else(DownloadResult::failed)
    }

    async fn cancellable<F: Future>(&self, future: F) -> Result<F::Output, String> {
        let mut future = pin!(future);
        loop {
            if self.cancelled.load(Ordering::SeqCst) {
                return Err("Cancelled".to_owned());
            }
            if let Ok(output) = tokio::time::timeout(CANCEL_POLL, future.as_mut()).await {
                return Ok(output);
            }
        }
    }

    async fn get(&self, client: &Client, url: Url) -> Result<Response, String> {
        let response = self
            .cancellable(client.get(url).send())
            .await?
            .map_err(describe)?;
        if response.status().is_success() {
            Ok(response)
        } else {
            Err(format!("HTTP error {}", response.status()))
        }
    }

    async fn run(
        &self,
        id: &str,
        task: Task,
        options: &DownloadOptions,
    ) -> Result<DownloadResult, String> {
        let client = build_client(options)?;
        let url = Url::parse_with_params(&self.endpoint, [("id", id), ("export", "download")])
            .map_err(|error| error.to_string())?;
        let response = self.get(&client, url.clone()).await?;
        let fallback = format!("file_{id}");

        if let Some(name) = attachment_name(&response) {
            return self.save(response, &name, &fallback, task, options).await;
        }

        let html = self.cancellable(response.text()).await?.map_err(describe)?;

        if html.contains("accounts.google.com") {
            return Err("Requires authentication".to_owned());
        }
        if !html.contains("Virus scan warning") && !html.contains("download-form") {
            return Err("Unknown error".to_owned());
        }

        let action = parse::form_action(&html);
        let form_id = parse::input_value(&html, "id");
        let uuid = parse::input_value(&html, "uuid");
        if action.is_empty() || form_id.is_empty() || uuid.is_empty() {
            return Err("Failed to parse form".to_owned());
        }

        let mut confirmed = url
            .join(&action)
            .map_err(|_| "Failed to parse form".to_owned())?;
        confirmed
            .query_pairs_mut()
            .append_pair("id", &form_id)
            .append_pair("export", &parse::input_value(&html, "export"))
            .append_pair("confirm", &parse::input_value(&html, "confirm"))
            .append_pair("uuid", &uuid);

        let response = self.get(&client, confirmed).await?;
        let header_name = attachment_name(&response);
        if header_name.is_none() && is_html(&response) {
            return Err("Server returned an HTML page instead of the file".to_owned());
        }
        let name = parse::filename_from_html(&html)
            .or(header_name)
            .unwrap_or_default();

        self.save(response, &name, &fallback, task, options).await
    }

    async fn save(
        &self,
        response: Response,
        name: &str,
        fallback: &str,
        task: Task,
        options: &DownloadOptions,
    ) -> Result<DownloadResult, String> {
        let filename = parse::sanitize_filename(name).unwrap_or_else(|| fallback.to_owned());
        let path = options.output_dir.join(&filename);

        {
            let mut progress = lock(&self.progress);
            let slot = progress.slot(task.index, task.total);
            *slot = ProgressInfo {
                filename: filename.clone(),
                current_file: task.index as i32,
                total_files: task.total as i32,
                is_active: true,
                ..ProgressInfo::default()
            };
        }

        let started = Instant::now();
        let written = self
            .write_body(response, &path, &filename, task, options, started)
            .await;
        lock(&self.progress).slot(task.index, task.total).is_active = false;

        let filesize = written?;
        let seconds = started.elapsed().as_secs_f64().max(1.0);
        Ok(DownloadResult {
            success: true,
            filename,
            filesize,
            speed: filesize as f64 / MEGABYTE / seconds,
            error: String::new(),
        })
    }

    async fn write_body(
        &self,
        mut response: Response,
        path: &Path,
        filename: &str,
        task: Task,
        options: &DownloadOptions,
        started: Instant,
    ) -> Result<u64, String> {
        let file = File::create(path).map_err(|error| format!("Cannot create file: {error}"))?;
        let capacity = options.buffer_size.clamp(8 * 1024, 16 * 1024 * 1024);
        let mut out = BufWriter::with_capacity(capacity, file);
        let total = response.content_length().unwrap_or(0);
        let mut downloaded = 0_u64;

        while let Some(chunk) = self
            .cancellable(response.chunk())
            .await?
            .map_err(describe)?
        {
            out.write_all(&chunk)
                .map_err(|error| format!("Cannot write file: {error}"))?;
            downloaded += chunk.len() as u64;
            self.report(filename, downloaded, total, task, started);
        }

        out.flush()
            .map_err(|error| format!("Cannot write file: {error}"))?;
        Ok(downloaded)
    }

    fn report(&self, filename: &str, downloaded: u64, total: u64, task: Task, started: Instant) {
        let seconds = started.elapsed().as_secs_f64();
        if total == 0 || seconds < 1.0 {
            return;
        }

        let mb_downloaded = downloaded as f64 / MEGABYTE;
        let info = ProgressInfo {
            filename: filename.to_owned(),
            total_size: total,
            downloaded_size: downloaded,
            percent: (downloaded.saturating_mul(100) / total) as i32,
            speed: mb_downloaded / seconds,
            mb_downloaded,
            mb_total: total as f64 / MEGABYTE,
            current_file: task.index as i32,
            total_files: task.total as i32,
            is_active: true,
        };
        *lock(&self.progress).slot(task.index, task.total) = info.clone();

        let callback = lock(&self.progress_callback).clone();
        if let Some(callback) = callback {
            callback(&info);
        }
    }
}
