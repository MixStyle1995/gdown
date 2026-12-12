use std::ffi::{c_char, c_void, CStr, CString};
use std::path::PathBuf;

use crate::{extract_file_id, utils, DownloadOptions, DownloadResult, Downloader, ProgressInfo};

#[repr(C)]
pub struct GdProgress {
    filename: *const c_char,
    total_size: u64,
    downloaded_size: u64,
    percent: i32,
    speed: f64,
    mb_downloaded: f64,
    mb_total: f64,
    current_file: i32,
    total_files: i32,
    is_active: i32,
}

#[repr(C)]
pub struct GdResult {
    success: i32,
    filename: *const c_char,
    filesize: u64,
    speed: f64,
    error: *const c_char,
}

#[repr(C)]
pub struct GdOptions {
    max_concurrent: i32,
    buffer_size: i32,
    use_http2: i32,
    show_progress: i32,
    verify_tls: i32,
    output_dir: *const c_char,
}

type StringSink = unsafe extern "C" fn(*mut c_void, *const c_char);
type ProgressSink = unsafe extern "C" fn(*mut c_void, *const GdProgress);
type ResultSink = unsafe extern "C" fn(*mut c_void, usize, *const GdResult);
type CompletionSink = unsafe extern "C" fn(*mut c_void, *const GdResult);

fn c_string(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

unsafe fn text(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    CStr::from_ptr(pointer).to_string_lossy().into_owned()
}

unsafe fn options(raw: *const GdOptions) -> DownloadOptions {
    let Some(raw) = raw.as_ref() else {
        return DownloadOptions::default();
    };
    DownloadOptions {
        max_concurrent: raw.max_concurrent.max(1) as usize,
        buffer_size: raw.buffer_size.max(0) as usize,
        use_http2: raw.use_http2 != 0,
        show_progress: raw.show_progress != 0,
        verify_tls: raw.verify_tls != 0,
        output_dir: PathBuf::from(text(raw.output_dir)),
    }
}

fn with_progress(info: &ProgressInfo, use_it: impl FnOnce(&GdProgress)) {
    let filename = c_string(&info.filename);
    use_it(&GdProgress {
        filename: filename.as_ptr(),
        total_size: info.total_size,
        downloaded_size: info.downloaded_size,
        percent: info.percent,
        speed: info.speed,
        mb_downloaded: info.mb_downloaded,
        mb_total: info.mb_total,
        current_file: info.current_file,
        total_files: info.total_files,
        is_active: info.is_active.into(),
    });
}

fn with_result(result: &DownloadResult, use_it: impl FnOnce(&GdResult)) {
    let filename = c_string(&result.filename);
    let error = c_string(&result.error);
    use_it(&GdResult {
        success: result.success.into(),
        filename: filename.as_ptr(),
        filesize: result.filesize,
        speed: result.speed,
        error: error.as_ptr(),
    });
}

#[no_mangle]
pub extern "C" fn gd_new() -> *mut Downloader {
    Box::into_raw(Box::new(Downloader::new()))
}

#[no_mangle]
pub unsafe extern "C" fn gd_free(handle: *mut Downloader) {
    if !handle.is_null() {
        drop(Box::from_raw(handle));
    }
}

#[no_mangle]
pub unsafe extern "C" fn gd_cancel(handle: *const Downloader) {
    if let Some(downloader) = handle.as_ref() {
        downloader.cancel();
    }
}

#[no_mangle]
pub unsafe extern "C" fn gd_is_downloading(handle: *const Downloader) -> i32 {
    handle
        .as_ref()
        .is_some_and(Downloader::is_downloading)
        .into()
}

#[no_mangle]
pub unsafe extern "C" fn gd_set_progress_callback(
    handle: *const Downloader,
    callback: Option<ProgressSink>,
    user: *mut c_void,
) {
    let (Some(downloader), Some(callback)) = (handle.as_ref(), callback) else {
        return;
    };
    let user = user as usize;
    downloader.set_progress_callback(move |info| {
        with_progress(info, |raw| unsafe { callback(user as *mut c_void, raw) });
    });
}

#[no_mangle]
pub unsafe extern "C" fn gd_set_completion_callback(
    handle: *const Downloader,
    callback: Option<CompletionSink>,
    user: *mut c_void,
) {
    let (Some(downloader), Some(callback)) = (handle.as_ref(), callback) else {
        return;
    };
    let user = user as usize;
    downloader.set_completion_callback(move |result| {
        with_result(result, |raw| unsafe { callback(user as *mut c_void, raw) });
    });
}

#[no_mangle]
pub unsafe extern "C" fn gd_download_file(
    handle: *const Downloader,
    id_or_url: *const c_char,
    raw_options: *const GdOptions,
    sink: ResultSink,
    user: *mut c_void,
) {
    let Some(downloader) = handle.as_ref() else {
        return;
    };
    let result = downloader.download_file(&text(id_or_url), &options(raw_options));
    with_result(&result, |raw| sink(user, 0, raw));
}

#[no_mangle]
pub unsafe extern "C" fn gd_download_files(
    handle: *const Downloader,
    ids_or_urls: *const *const c_char,
    count: usize,
    raw_options: *const GdOptions,
    sink: ResultSink,
    user: *mut c_void,
) {
    let Some(downloader) = handle.as_ref() else {
        return;
    };
    if ids_or_urls.is_null() {
        return;
    }
    let inputs: Vec<String> = std::slice::from_raw_parts(ids_or_urls, count)
        .iter()
        .map(|&pointer| text(pointer))
        .collect();
    let results = downloader.download_files(&inputs, &options(raw_options));
    for (position, result) in results.iter().enumerate() {
        with_result(result, |raw| sink(user, position, raw));
    }
}

#[no_mangle]
pub unsafe extern "C" fn gd_progress(
    handle: *const Downloader,
    file_index: i32,
    sink: ProgressSink,
    user: *mut c_void,
) {
    let Some(downloader) = handle.as_ref() else {
        return;
    };
    let info = if file_index < 0 {
        downloader.progress_info()
    } else {
        downloader.file_progress_info(file_index)
    };
    with_progress(&info, |raw| sink(user, raw));
}

#[no_mangle]
pub unsafe extern "C" fn gd_extract_file_id(
    url_or_id: *const c_char,
    sink: StringSink,
    user: *mut c_void,
) {
    let id = extract_file_id(&text(url_or_id)).unwrap_or_default();
    sink(user, c_string(&id).as_ptr());
}

#[no_mangle]
pub unsafe extern "C" fn gd_load_urls_from_file(
    path: *const c_char,
    sink: StringSink,
    user: *mut c_void,
) {
    for url in utils::load_urls_from_file(text(path)) {
        sink(user, c_string(&url).as_ptr());
    }
}

#[no_mangle]
pub unsafe extern "C" fn gd_format_size(bytes: u64, sink: StringSink, user: *mut c_void) {
    sink(user, c_string(&utils::format_size(bytes)).as_ptr());
}

#[no_mangle]
pub unsafe extern "C" fn gd_format_speed(mbps: f64, sink: StringSink, user: *mut c_void) {
    sink(user, c_string(&utils::format_speed(mbps)).as_ptr());
}
