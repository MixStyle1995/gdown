use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct ProgressInfo {
    pub filename: String,
    pub total_size: u64,
    pub downloaded_size: u64,
    pub percent: i32,
    pub speed: f64,
    pub mb_downloaded: f64,
    pub mb_total: f64,
    pub current_file: i32,
    pub total_files: i32,
    pub is_active: bool,
}

#[derive(Debug, Clone, Default)]
pub struct DownloadResult {
    pub success: bool,
    pub filename: String,
    pub filesize: u64,
    pub speed: f64,
    pub error: String,
}

impl DownloadResult {
    pub(crate) fn failed(error: impl Into<String>) -> Self {
        Self {
            error: error.into(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone)]
pub struct DownloadOptions {
    pub max_concurrent: usize,
    pub buffer_size: usize,
    pub use_http2: bool,
    pub show_progress: bool,
    pub verify_tls: bool,
    pub output_dir: PathBuf,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            max_concurrent: 3,
            buffer_size: 1024 * 1024,
            use_http2: true,
            show_progress: true,
            verify_tls: true,
            output_dir: PathBuf::from("."),
        }
    }
}
