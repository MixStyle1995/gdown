# gdown (Rust)

Thư viện tải file từ Google Drive, chuyển từ bản C++ `gdown-cpp` (port của https://github.com/wkentaro/gdown).
Dùng được từ Rust (crate `gdown`) và từ C++ (`gdown.lib` + `include/GDriveDownloader.h`).

## Cấu trúc

```
Cargo.toml
Cargo.lock
.gitignore
build.bat
.cargo/config.toml
include/GDriveDownloader.h
examples/basic.rs
src/lib.rs
src/downloader.rs
src/parse.rs
src/types.rs
src/utils.rs
src/ffi.rs
src/tests.rs
```

## Yêu cầu

- Rust 1.85 trở lên
- Visual Studio 2017 trở lên (MSVC build tools)
- Windows 10 trở lên để chạy

Không còn cần libcurl, OpenSSL, zlib. TLS dùng SChannel của Windows.

## Build

Chạy `build.bat` để build cả x86 và x64, hoặc `build.bat x86` / `build.bat x64`.
Kết quả nằm ở `dist/x86/gdown.lib`, `dist/x64/gdown.lib` và `dist/include/GDriveDownloader.h`.

Build thủ công:

```
rustup target add i686-pc-windows-msvc
cargo build --release --target i686-pc-windows-msvc
```

Kết quả: `target/i686-pc-windows-msvc/release/gdown.lib`. Bản x64 dùng `x86_64-pc-windows-msvc`.
CRT được liên kết tĩnh (`/MT`), đặt trong `.cargo/config.toml`.

## Dùng từ C++

Thêm `include/` vào Include Directories và thư mục chứa `gdown.lib` vào Library Directories.
Header tự khai báo các thư viện cần link. Project C++ để Runtime Library là `/MT`.

```cpp
#include "GDriveDownloader.h"

GDrive::Downloader downloader;
GDrive::DownloadOptions options;
options.outputDir = "downloads";

auto result = downloader.DownloadFile("FILE_ID", options);
```

## Dùng từ Rust

```rust
use gdown::{DownloadOptions, Downloader};

let downloader = Downloader::new();
let result = downloader.download_file("FILE_ID", &DownloadOptions::default());
```

Các hàm tải là blocking. Không gọi trực tiếp từ bên trong một tokio runtime.

Thử nhanh:

```
cargo run --release --example basic -- <url-hoặc-id>
```

## Ghi chú hành vi

- Thư mục `outputDir` phải tồn tại.
- `Cancel()` có hiệu lực vĩnh viễn với đối tượng đó, tạo `Downloader` mới để tải tiếp.
- Completion callback chỉ được gọi bởi `DownloadFiles`.
- Callback có thể được gọi đồng thời từ nhiều luồng.
- Tên file trả về và progress là UTF-8.
- Chứng chỉ TLS được kiểm tra. Tắt bằng `verifyTls = false`.

## Test

```
cargo test
```

## License

MIT
