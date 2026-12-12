use gdown::{utils, DownloadOptions, Downloader};

fn main() {
    let inputs: Vec<String> = std::env::args().skip(1).collect();
    if inputs.is_empty() {
        eprintln!("usage: cargo run --release --example basic -- <url-or-id>...");
        std::process::exit(2);
    }

    let downloader = Downloader::new();
    downloader.set_progress_callback(|info| {
        eprint!(
            "\r[{}/{}] {} {}% {}",
            info.current_file,
            info.total_files,
            info.filename,
            info.percent,
            utils::format_speed(info.speed)
        );
    });

    let results = downloader.download_files(&inputs, &DownloadOptions::default());
    eprintln!();
    let mut failed = false;
    for (input, result) in inputs.iter().zip(&results) {
        if result.success {
            println!(
                "{} ({})",
                result.filename,
                utils::format_size(result.filesize)
            );
        } else {
            failed = true;
            eprintln!("{input}: {}", result.error);
        }
    }
    if failed {
        std::process::exit(1);
    }
}
