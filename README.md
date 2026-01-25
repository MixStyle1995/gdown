# gdown-cpp (Google Drive Downloader for C++)

🚀 **gdown-cpp** là thư viện C++ dùng để tải file từ **Google Drive**, được port từ dự án Python **gdown**.

Nguồn Python gốc:
👉 https://github.com/wkentaro/gdown

Thư viện được build dưới dạng **static library (`gdown.lib`)** để dễ dàng liên kết vào các project C++ (Visual Studio).

---

## ✨ Tính năng

- Tải file Google Drive bằng **URL hoặc File ID**
- Hỗ trợ **file lớn (confirm token)**
- Theo dõi tiến trình tải (progress)
- Callback khi hoàn thành
- Không cần Python runtime
- Phù hợp cho tool, launcher, game server, bot C++

---

## 📦 Phụ thuộc

Bắt buộc:

- **libcurl**
- **OpenSSL**
- **zlib**

Thư viện hệ thống Windows:

- ws2_32
- crypt32
- advapi32

---

## 🛠️ Build

### Yêu cầu

- Windows
- Visual Studio 2015 trở lên
- CMake (khuyến nghị)

### Build

```bash
mkdir build
cd build
cmake .. -DCMAKE_BUILD_TYPE=Release
cmake --build . --config Release
```

Sau khi build thành công:

```
gdown.lib
```

---

## 🔗 Liên kết vào project C++

### Include

```cpp
#include "GDriveDownloader.h"
```

### Link library

```text
gdown.lib
libcurl.lib
libssl.lib
libcrypto.lib
zlib.lib
ws2_32.lib
crypt32.lib
advapi32.lib
```

---

## 🚀 Sử dụng cơ bản

### Khởi tạo (bắt buộc)

```cpp
GDrive::Downloader::Initialize();
```

### Tải 1 file

```cpp
GDrive::Downloader downloader;

auto result = downloader.DownloadFile(
    "https://drive.google.com/file/d/FILE_ID/view"
);

if (result.success)
{
    // Download thành công
}
```

Hoặc dùng File ID:

```cpp
auto result = downloader.DownloadFile("FILE_ID");
```

---

## ⚙️ Tuỳ chọn tải (DownloadOptions)

```cpp
GDrive::DownloadOptions options;
options.outputDir = "downloads";
options.showProgress = true;

auto result = downloader.DownloadFile("FILE_ID", options);
```

---

## 📊 Progress Callback

```cpp
downloader.SetProgressCallback(
    [](const GDrive::ProgressInfo& info)
    {
        printf(
            "%s : %d%% (%.2f MB/s)\n",
            info.filename.c_str(),
            info.percent,
            info.speed
        );
    }
);
```

---

## ✅ Completion Callback

```cpp
downloader.SetCompletionCallback(
    [](bool success,
       const std::string& filename,
       size_t filesize,
       double speed,
       const std::string& error)
    {
        if (!success)
        {
            // xử lý lỗi
        }
    }
);
```

---

## 🛑 Huỷ download

```cpp
downloader.Cancel();
```

---

## 🧹 Cleanup

```cpp
GDrive::Downloader::Cleanup();
```

---

## 📄 License

MIT License (kế thừa từ dự án Python **gdown**)

https://github.com/wkentaro/gdown

---

## 🙏 Credit

- wkentaro / gdown (Python)
- libcurl
- OpenSSL
- zlib
