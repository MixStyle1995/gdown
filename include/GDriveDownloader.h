#pragma once

#include <cstddef>
#include <cstdint>
#include <functional>
#include <string>
#include <vector>

#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

#ifdef _MSC_VER
#pragma comment(lib, "gdown.lib")
#pragma comment(lib, "advapi32.lib")
#pragma comment(lib, "bcrypt.lib")
#pragma comment(lib, "crypt32.lib")
#pragma comment(lib, "dbghelp.lib")
#pragma comment(lib, "ncrypt.lib")
#pragma comment(lib, "ntdll.lib")
#pragma comment(lib, "secur32.lib")
#pragma comment(lib, "userenv.lib")
#pragma comment(lib, "ws2_32.lib")
#endif

namespace GDrive
{
    struct ProgressInfo
    {
        std::string filename;
        size_t totalSize = 0;
        size_t downloadedSize = 0;
        int percent = 0;
        double speed = 0;
        double mbDownloaded = 0;
        double mbTotal = 0;
        int currentFile = 0;
        int totalFiles = 0;
        bool isActive = false;
    };

    typedef std::function<void(const ProgressInfo& info)> ProgressCallback;

    typedef std::function<void(bool success, const std::string& filename,
        size_t filesize, double speed,
        const std::string& error)> CompletionCallback;

    struct DownloadResult
    {
        bool success = false;
        std::string filename;
        size_t filesize = 0;
        double speed = 0;
        std::string error;
    };

    struct DownloadOptions
    {
        int maxConcurrent = 3;
        int bufferSize = 1048576;
        bool useHttp2 = true;
        bool showProgress = true;
        std::string outputDir = ".";
        bool verifyTls = true;
    };

    namespace Ffi
    {
        struct Handle;

        struct Progress
        {
            const char* filename;
            uint64_t totalSize;
            uint64_t downloadedSize;
            int32_t percent;
            double speed;
            double mbDownloaded;
            double mbTotal;
            int32_t currentFile;
            int32_t totalFiles;
            int32_t isActive;
        };

        struct Result
        {
            int32_t success;
            const char* filename;
            uint64_t filesize;
            double speed;
            const char* error;
        };

        struct Options
        {
            int32_t maxConcurrent;
            int32_t bufferSize;
            int32_t useHttp2;
            int32_t showProgress;
            int32_t verifyTls;
            const char* outputDir;
        };

        extern "C"
        {
            typedef void (*StringSink)(void* user, const char* text);
            typedef void (*ProgressSink)(void* user, const Progress* info);
            typedef void (*ResultSink)(void* user, size_t index, const Result* result);
            typedef void (*CompletionSink)(void* user, const Result* result);

            Handle* gd_new();
            void gd_free(Handle* handle);
            void gd_cancel(const Handle* handle);
            int32_t gd_is_downloading(const Handle* handle);
            void gd_set_progress_callback(const Handle* handle, ProgressSink callback, void* user);
            void gd_set_completion_callback(const Handle* handle, CompletionSink callback, void* user);
            void gd_download_file(const Handle* handle, const char* idOrUrl,
                const Options* options, ResultSink sink, void* user);
            void gd_download_files(const Handle* handle, const char* const* idsOrUrls, size_t count,
                const Options* options, ResultSink sink, void* user);
            void gd_progress(const Handle* handle, int32_t fileIndex, ProgressSink sink, void* user);
            void gd_extract_file_id(const char* urlOrId, StringSink sink, void* user);
            void gd_load_urls_from_file(const char* path, StringSink sink, void* user);
            void gd_format_size(uint64_t bytes, StringSink sink, void* user);
            void gd_format_speed(double mbps, StringSink sink, void* user);
        }

        inline std::string ToUtf8(const std::string& text)
        {
#ifdef _WIN32
            if (text.empty() || MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS,
                text.c_str(), -1, nullptr, 0) > 0)
            {
                return text;
            }

            const int wideSize = MultiByteToWideChar(CP_ACP, 0, text.c_str(), -1, nullptr, 0);
            if (wideSize <= 0)
            {
                return text;
            }
            std::wstring wide(wideSize, L'\0');
            MultiByteToWideChar(CP_ACP, 0, text.c_str(), -1, &wide[0], wideSize);

            const int size = WideCharToMultiByte(CP_UTF8, 0, wide.c_str(), -1,
                nullptr, 0, nullptr, nullptr);
            if (size <= 0)
            {
                return text;
            }
            std::string utf8(size, '\0');
            WideCharToMultiByte(CP_UTF8, 0, wide.c_str(), -1, &utf8[0], size, nullptr, nullptr);
            utf8.resize(size - 1);
            return utf8;
#else
            return text;
#endif
        }

        inline ProgressInfo Convert(const Progress& raw)
        {
            ProgressInfo info;
            info.filename = raw.filename;
            info.totalSize = static_cast<size_t>(raw.totalSize);
            info.downloadedSize = static_cast<size_t>(raw.downloadedSize);
            info.percent = raw.percent;
            info.speed = raw.speed;
            info.mbDownloaded = raw.mbDownloaded;
            info.mbTotal = raw.mbTotal;
            info.currentFile = raw.currentFile;
            info.totalFiles = raw.totalFiles;
            info.isActive = raw.isActive != 0;
            return info;
        }

        inline DownloadResult Convert(const Result& raw)
        {
            DownloadResult result;
            result.success = raw.success != 0;
            result.filename = raw.filename;
            result.filesize = static_cast<size_t>(raw.filesize);
            result.speed = raw.speed;
            result.error = raw.error;
            return result;
        }

        inline Options Convert(const DownloadOptions& options, const std::string& outputDir)
        {
            return Options{ options.maxConcurrent, options.bufferSize, options.useHttp2,
                options.showProgress, options.verifyTls, outputDir.c_str() };
        }

        inline void AssignString(void* user, const char* text)
        {
            *static_cast<std::string*>(user) = text;
        }

        inline void AppendString(void* user, const char* text)
        {
            static_cast<std::vector<std::string>*>(user)->emplace_back(text);
        }

        inline void AssignProgress(void* user, const Progress* raw)
        {
            *static_cast<ProgressInfo*>(user) = Convert(*raw);
        }

        inline void AssignResult(void* user, size_t index, const Result* raw)
        {
            static_cast<DownloadResult*>(user)[index] = Convert(*raw);
        }
    }

    class Downloader
    {
    public:
        Downloader() : handle(Ffi::gd_new())
        {
        }

        ~Downloader()
        {
            Ffi::gd_free(handle);
        }

        Downloader(const Downloader&) = delete;
        Downloader& operator=(const Downloader&) = delete;

        static void Initialize()
        {
        }

        static void Cleanup()
        {
        }

        static std::string ExtractFileId(const std::string& urlOrId)
        {
            std::string id;
            Ffi::gd_extract_file_id(urlOrId.c_str(), Ffi::AssignString, &id);
            return id;
        }

        DownloadResult DownloadFile(const std::string& fileIdOrUrl)
        {
            return DownloadFile(fileIdOrUrl, DownloadOptions());
        }

        DownloadResult DownloadFile(const std::string& fileIdOrUrl, const DownloadOptions& options)
        {
            const std::string outputDir = Ffi::ToUtf8(options.outputDir);
            const Ffi::Options raw = Ffi::Convert(options, outputDir);
            DownloadResult result;
            Ffi::gd_download_file(handle, fileIdOrUrl.c_str(), &raw, Ffi::AssignResult, &result);
            return result;
        }

        std::vector<DownloadResult> DownloadFiles(const std::vector<std::string>& fileIdsOrUrls)
        {
            return DownloadFiles(fileIdsOrUrls, DownloadOptions());
        }

        std::vector<DownloadResult> DownloadFiles(const std::vector<std::string>& fileIdsOrUrls,
            const DownloadOptions& options)
        {
            std::vector<const char*> inputs;
            inputs.reserve(fileIdsOrUrls.size());
            for (const std::string& input : fileIdsOrUrls)
            {
                inputs.push_back(input.c_str());
            }

            const std::string outputDir = Ffi::ToUtf8(options.outputDir);
            const Ffi::Options raw = Ffi::Convert(options, outputDir);
            std::vector<DownloadResult> results(inputs.size());
            Ffi::gd_download_files(handle, inputs.data(), inputs.size(), &raw,
                Ffi::AssignResult, results.data());
            return results;
        }

        ProgressInfo GetProgressInfo() const
        {
            ProgressInfo info;
            Ffi::gd_progress(handle, -1, Ffi::AssignProgress, &info);
            return info;
        }

        ProgressInfo GetProgressInfo(int fileIndex) const
        {
            ProgressInfo info;
            if (fileIndex >= 0)
            {
                Ffi::gd_progress(handle, fileIndex, Ffi::AssignProgress, &info);
            }
            return info;
        }

        void SetProgressCallback(ProgressCallback callback)
        {
            progressCallback = std::move(callback);
            Ffi::gd_set_progress_callback(handle, &Downloader::OnProgress, this);
        }

        void SetCompletionCallback(CompletionCallback callback)
        {
            completionCallback = std::move(callback);
            Ffi::gd_set_completion_callback(handle, &Downloader::OnCompletion, this);
        }

        void Cancel()
        {
            Ffi::gd_cancel(handle);
        }

        bool IsDownloading() const
        {
            return Ffi::gd_is_downloading(handle) != 0;
        }

    private:
        static void OnProgress(void* user, const Ffi::Progress* raw)
        {
            const Downloader* self = static_cast<Downloader*>(user);
            try
            {
                if (self->progressCallback)
                {
                    self->progressCallback(Ffi::Convert(*raw));
                }
            }
            catch (...)
            {
            }
        }

        static void OnCompletion(void* user, const Ffi::Result* raw)
        {
            const Downloader* self = static_cast<Downloader*>(user);
            try
            {
                if (self->completionCallback)
                {
                    const DownloadResult result = Ffi::Convert(*raw);
                    self->completionCallback(result.success, result.filename,
                        result.filesize, result.speed, result.error);
                }
            }
            catch (...)
            {
            }
        }

        Ffi::Handle* handle;
        ProgressCallback progressCallback;
        CompletionCallback completionCallback;
    };

    namespace Utils
    {
        inline std::vector<std::string> LoadUrlsFromFile(const std::string& filepath)
        {
            std::vector<std::string> urls;
            Ffi::gd_load_urls_from_file(Ffi::ToUtf8(filepath).c_str(), Ffi::AppendString, &urls);
            return urls;
        }

        inline std::string FormatSize(size_t bytes)
        {
            std::string text;
            Ffi::gd_format_size(bytes, Ffi::AssignString, &text);
            return text;
        }

        inline std::string FormatSpeed(double mbps)
        {
            std::string text;
            Ffi::gd_format_speed(mbps, Ffi::AssignString, &text);
            return text;
        }
    }
}
