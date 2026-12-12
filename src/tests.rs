use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::parse::{filename_from_disposition, sanitize_filename};
use crate::{extract_file_id, utils, DownloadOptions, Downloader};

fn respond(stream: &mut TcpStream, status: &str, headers: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/uc", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            thread::spawn(move || {
                let mut buffer = [0_u8; 4096];
                let length = stream.read(&mut buffer).unwrap();
                let request = String::from_utf8_lossy(&buffer[..length]).into_owned();
                let path = request.split_whitespace().nth(1).unwrap_or_default();
                if path.starts_with("/uc?id=small") {
                    respond(
                        &mut stream,
                        "200 OK",
                        "Content-Disposition: attachment; filename=\"..\\..\\a.txt\"\r\n",
                        b"hello accounts.google.com",
                    );
                } else if path.starts_with("/uc?id=big") {
                    let page = "<p>Virus scan warning</p>\
                        <span class=\"uc-name-size\"><a href=\"x\">b&amp;g.bin</a></span>\
                        <form id=\"download-form\" action=\"/download\">\
                        <input type=\"hidden\" name=\"id\" value=\"big\">\
                        <input type=\"hidden\" name=\"export\" value=\"download\">\
                        <input type=\"hidden\" name=\"confirm\" value=\"t\">\
                        <input type=\"hidden\" name=\"uuid\" value=\"u-1\"></form>";
                    respond(
                        &mut stream,
                        "200 OK",
                        "Content-Type: text/html\r\nSet-Cookie: s=1; Path=/\r\n",
                        page.as_bytes(),
                    );
                } else if path == "/download?id=big&export=download&confirm=t&uuid=u-1"
                    && request.to_ascii_lowercase().contains("cookie: s=1")
                {
                    respond(&mut stream, "200 OK", "", &[7_u8; 100_000]);
                } else if path.starts_with("/uc?id=stall") {
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Disposition: attachment; \
                          filename=\"s.bin\"\r\nContent-Length: 1000\r\n\r\nabc",
                    );
                    thread::sleep(Duration::from_secs(30));
                } else if path.starts_with("/uc?id=login") {
                    respond(
                        &mut stream,
                        "200 OK",
                        "Content-Type: text/html\r\n",
                        b"<a href=\"https://accounts.google.com/x\">",
                    );
                } else {
                    respond(&mut stream, "404 Not Found", "", b"no");
                }
            });
        }
    });
    endpoint
}

fn options(name: &str) -> DownloadOptions {
    let output_dir = std::env::temp_dir().join(format!("gdown-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&output_dir).unwrap();
    DownloadOptions {
        output_dir,
        ..DownloadOptions::default()
    }
}

fn link(id: &str) -> String {
    format!("https://drive.google.com/file/d/{id}/view")
}

#[test]
fn downloads_direct_and_confirmed_files() {
    let downloader = Downloader::with_endpoint(&serve());
    let options = options("batch");
    let inputs = [
        link("small"),
        link("big"),
        "bad".into(),
        link("login"),
        link("gone"),
    ];
    let results = downloader.download_files(&inputs, &options);

    assert!(results[0].success, "{}", results[0].error);
    assert_eq!(results[0].filename, "a.txt");
    assert_eq!(results[0].filesize, 25);
    assert!(results[1].success, "{}", results[1].error);
    assert_eq!(results[1].filename, "b&g.bin");
    assert_eq!(
        std::fs::read(options.output_dir.join("b&g.bin")).unwrap(),
        vec![7_u8; 100_000]
    );
    assert_eq!(results[2].error, "Invalid file ID or URL");
    assert_eq!(results[3].error, "Requires authentication");
    assert!(results[4].error.starts_with("HTTP error 404"));
    assert!(!downloader.is_downloading());
    std::fs::remove_dir_all(&options.output_dir).unwrap();
}

#[test]
fn cancel_interrupts_a_stalled_transfer() {
    let downloader = Arc::new(Downloader::with_endpoint(&serve()));
    let canceller = Arc::clone(&downloader);
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        canceller.cancel();
    });
    let options = options("cancel");
    let started = Instant::now();
    let result = downloader.download_file(&link("stall"), &options);

    assert_eq!(result.error, "Cancelled");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(!downloader.progress_info().is_active);
    assert_eq!(
        downloader.download_file(&link("small"), &options).error,
        "Cancelled"
    );
    std::fs::remove_dir_all(&options.output_dir).unwrap();
}

#[test]
fn parses_ids_names_and_sizes() {
    assert_eq!(extract_file_id(&link("abc")).as_deref(), Some("abc"));
    assert_eq!(
        extract_file_id("https://x/uc?export=d&id=q_1").as_deref(),
        Some("q_1")
    );
    assert_eq!(
        extract_file_id(&"a".repeat(25)).map(|id| id.len()),
        Some(25)
    );
    assert_eq!(extract_file_id("short"), None);
    assert_eq!(
        filename_from_disposition(b"attachment; filename=\"x\"; filename*=UTF-8''%E1%BB%87.zip")
            .as_deref(),
        Some("ệ.zip")
    );
    assert_eq!(sanitize_filename("../.."), None);
    assert_eq!(sanitize_filename("a:b?.txt").as_deref(), Some("a_b_.txt"));
    assert_eq!(sanitize_filename("nul.txt").as_deref(), Some("_nul.txt"));
    assert_eq!(utils::format_size(1536), "1.50 KB");
    assert_eq!(utils::format_speed(2.0), "2.00 MB/s");
}
