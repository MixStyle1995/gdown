#define CURL_STATICLIB
#include "GDriveDownloader.h"
#include <curl/curl.h>
#include <fstream>
#include <regex>
#include <thread>
#include <mutex>
#include <chrono>
#include <atomic>
#include <queue>
#include <sstream>
#include <iomanip>
#include <map>

#pragma comment(lib, "libcurl.lib")
#pragma comment(lib, "libssl.lib")
#pragma comment(lib, "libcrypto.lib")
#pragma comment(lib, "zlib.lib")
#pragma comment(lib, "ws2_32.lib")
#pragma comment(lib, "crypt32.lib")
#pragma comment(lib, "advapi32.lib")
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "iphlpapi.lib")
#pragma comment(lib, "secur32.lib")

namespace GDrive
{
    // Internal progress data
    struct ProgressData
    {
        curl_off_t downloaded;
        curl_off_t total;
        std::chrono::steady_clock::time_point startTime;
        std::mutex mutex;
        std::string filename;
        int fileIndex;
        int totalFiles;
        ProgressCallback callback;
        ProgressInfo* sharedInfo;  // Pointer to shared progress info
        std::atomic<bool>* cancelled;  // Pointer to cancelled flag
    };

    // CURL callbacks
    static size_t WriteFile(char* ptr, size_t size, size_t nmemb, void* stream)
    {
        std::ofstream* out = (std::ofstream*)stream;
        out->write(ptr, size * nmemb);
        return size * nmemb;
    }

    static size_t WriteString(char* ptr, size_t nmemb, size_t size, void* userdata)
    {
        std::string* str = (std::string*)userdata;
        str->append(ptr, nmemb * size);
        return nmemb * size;
    }

    static size_t HeaderCallback(char* buffer, size_t size, size_t nitems, void* userdata)
    {
        std::string* filename = (std::string*)userdata;
        std::string header(buffer, size * nitems);

        if (header.find("Content-Disposition:") == 0 ||
            header.find("content-disposition:") == 0)
        {
            std::regex pattern1("filename\\*=UTF-8''([^;\\r\\n]+)");
            std::smatch match;
            if (std::regex_search(header, match, pattern1))
            {
                std::string encoded = match[1].str();
                std::string decoded;
                for (size_t i = 0; i < encoded.length(); i++)
                {
                    if (encoded[i] == '%' && i + 2 < encoded.length())
                    {
                        int value;
                        sscanf(encoded.substr(i + 1, 2).c_str(), "%x", &value);
                        decoded += (char)value;
                        i += 2;
                    }
                    else
                    {
                        decoded += encoded[i];
                    }
                }
                if (!decoded.empty())
                {
                    *filename = decoded;
                    return nitems * size;
                }
            }

            std::regex pattern2("filename=\"([^\"]+)\"");
            if (std::regex_search(header, match, pattern2))
            {
                *filename = match[1].str();
            }
        }

        return nitems * size;
    }

    static int ProgressCallbackInternal(void* clientp, curl_off_t dltotal, curl_off_t dlnow,
        curl_off_t ultotal, curl_off_t ulnow)
    {
        ProgressData* data = (ProgressData*)clientp;


        // CHECK CANCELLED FLAG - Return 1 to abort CURL
        if (data->cancelled && data->cancelled->load())
        {
            return 1;  // Non-zero = abort transfer
        }
        if (dltotal > 0)
        {
            std::lock_guard<std::mutex> lock(data->mutex);

            auto now = std::chrono::steady_clock::now();
            auto elapsed = std::chrono::duration_cast<std::chrono::seconds>(
                now - data->startTime).count();

            if (elapsed > 0)
            {
                int percent = (int)((dlnow * 100) / dltotal);
                double mbDownloaded = dlnow / (1024.0 * 1024.0);
                double mbTotal = dltotal / (1024.0 * 1024.0);
                double speed = mbDownloaded / elapsed;

                // Update shared progress info
                if (data->sharedInfo)
                {
                    data->sharedInfo->filename = data->filename;
                    data->sharedInfo->totalSize = (size_t)dltotal;
                    data->sharedInfo->downloadedSize = (size_t)dlnow;
                    data->sharedInfo->percent = percent;
                    data->sharedInfo->speed = speed;
                    data->sharedInfo->mbDownloaded = mbDownloaded;
                    data->sharedInfo->mbTotal = mbTotal;
                    data->sharedInfo->currentFile = data->fileIndex;
                    data->sharedInfo->totalFiles = data->totalFiles;
                    data->sharedInfo->isActive = true;
                }

                // Call user callback
                if (data->callback)
                {
                    ProgressInfo info;
                    info.filename = data->filename;
                    info.totalSize = (size_t)dltotal;
                    info.downloadedSize = (size_t)dlnow;
                    info.percent = percent;
                    info.speed = speed;
                    info.mbDownloaded = mbDownloaded;
                    info.mbTotal = mbTotal;
                    info.currentFile = data->fileIndex;
                    info.totalFiles = data->totalFiles;
                    info.isActive = true;

                    data->callback(info);
                }
            }
        }

        return 0;
    }

    // Helper functions (same as before)
    static std::string ExtractValue(const std::string& html, const std::string& inputName)
    {
        std::string pattern = "<input[^>]+name=\"" + inputName + "\"[^>]+value=\"([^\"]+)\"";
        std::regex regex(pattern);
        std::smatch match;

        if (std::regex_search(html, match, regex))
            return match[1].str();

        pattern = "<input[^>]+value=\"([^\"]+)\"[^>]+name=\"" + inputName + "\"";
        regex = std::regex(pattern);

        if (std::regex_search(html, match, regex))
            return match[1].str();

        return "";
    }

    static std::string ExtractFormAction(const std::string& html)
    {
        std::regex regex("action=\"([^\"]+)\"");
        std::smatch match;

        if (std::regex_search(html, match, regex))
            return match[1].str();

        return "";
    }

    static std::string ExtractFilenameFromHTML(const std::string& html)
    {
        std::regex pattern1("<a href=\"/open\\?id=[^\"]+\">([^<]+)</a>");
        std::smatch match;
        if (std::regex_search(html, match, pattern1))
            return match[1].str();

        std::regex pattern2("class=\"uc-name-size\">\\s*<a[^>]*>([^<]+)</a>");
        if (std::regex_search(html, match, pattern2))
            return match[1].str();

        return "";
    }

    static CURL* CreateOptimizedCurl(const DownloadOptions& options)
    {
        CURL* curl = curl_easy_init();
        if (!curl) return NULL;

        curl_easy_setopt(curl, CURLOPT_TCP_NODELAY, 1L);
        curl_easy_setopt(curl, CURLOPT_BUFFERSIZE, (long)options.bufferSize);
        curl_easy_setopt(curl, CURLOPT_TCP_KEEPALIVE, 1L);

        if (options.useHttp2)
            curl_easy_setopt(curl, CURLOPT_HTTP_VERSION, CURL_HTTP_VERSION_2_0);

        curl_easy_setopt(curl, CURLOPT_ACCEPT_ENCODING, "");

        return curl;
    }

    // Downloader implementation
    class Downloader::Impl
    {
    public:
        ProgressCallback progressCallback;
        CompletionCallback completionCallback;
        std::atomic<bool> cancelled;
        std::atomic<bool> downloading;

        // Progress info for each file (thread-safe)
        mutable std::mutex progressMutex;
        std::map<int, ProgressInfo> progressMap;  // fileIndex -> ProgressInfo
        ProgressInfo currentProgress;  // For single file download

        Impl() : cancelled(false), downloading(false) {}

        DownloadResult DownloadSingle(const std::string& fileId, int index, int total,
            const DownloadOptions& options)
        {
            if (cancelled)
            {
                DownloadResult result;
                result.success = false;
                result.error = "Cancelled";
                return result;
            }

            downloading = true;

            DownloadResult result;
            result.success = false;

            CURL* curl = CreateOptimizedCurl(options);
            if (!curl)
            {
                result.error = "Failed to init CURL";
                downloading = false;
                return result;
            }

            struct curl_slist* headers = NULL;
            headers = curl_slist_append(headers,
                "User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36");

            std::string url1 = "https://drive.google.com/uc?id=" + fileId + "&export=download";

            curl_easy_setopt(curl, CURLOPT_URL, url1.c_str());
            curl_easy_setopt(curl, CURLOPT_FOLLOWLOCATION, 1L);
            curl_easy_setopt(curl, CURLOPT_MAXREDIRS, 10L);
            curl_easy_setopt(curl, CURLOPT_SSL_VERIFYPEER, 0L);
            curl_easy_setopt(curl, CURLOPT_SSL_VERIFYHOST, 0L);
            curl_easy_setopt(curl, CURLOPT_HTTPHEADER, headers);
            curl_easy_setopt(curl, CURLOPT_COOKIEFILE, "");
            curl_easy_setopt(curl, CURLOPT_COOKIEJAR, "");

            std::string html;
            std::string filename;

            curl_easy_setopt(curl, CURLOPT_WRITEFUNCTION,
                static_cast<curl_write_callback>(WriteString));
            curl_easy_setopt(curl, CURLOPT_WRITEDATA, &html);
            curl_easy_setopt(curl, CURLOPT_HEADERFUNCTION,
                static_cast<curl_write_callback>(HeaderCallback));
            curl_easy_setopt(curl, CURLOPT_HEADERDATA, &filename);

            CURLcode res = curl_easy_perform(curl);

            if (res != CURLE_OK)
            {
                result.error = curl_easy_strerror(res);
                curl_slist_free_all(headers);
                curl_easy_cleanup(curl);
                downloading = false;
                return result;
            }

            if (filename.empty())
                filename = ExtractFilenameFromHTML(html);

            if (filename.empty())
                filename = "file_" + fileId;

            if (html.find("accounts.google.com") != std::string::npos)
            {
                result.error = "Requires authentication";
                curl_slist_free_all(headers);
                curl_easy_cleanup(curl);
                downloading = false;
                return result;
            }

            if (html.find("Virus scan warning") != std::string::npos ||
                html.find("download-form") != std::string::npos)
            {
                std::string action = ExtractFormAction(html);
                std::string id = ExtractValue(html, "id");
                std::string exportVal = ExtractValue(html, "export");
                std::string confirm = ExtractValue(html, "confirm");
                std::string uuid = ExtractValue(html, "uuid");

                if (action.empty() || id.empty() || uuid.empty())
                {
                    result.error = "Failed to parse form";
                    curl_slist_free_all(headers);
                    curl_easy_cleanup(curl);
                    downloading = false;
                    return result;
                }

                std::string downloadUrl = action + "?id=" + id +
                    "&export=" + exportVal +
                    "&confirm=" + confirm +
                    "&uuid=" + uuid;

                std::string filepath = options.outputDir + "/" + filename;
                std::ofstream out(filepath, std::ios::binary);
                if (!out.is_open())
                {
                    result.error = "Cannot create file";
                    curl_slist_free_all(headers);
                    curl_easy_cleanup(curl);
                    downloading = false;
                    return result;
                }

                // Setup progress tracking
                ProgressInfo* progressPtr = nullptr;
                {
                    std::lock_guard<std::mutex> lock(progressMutex);
                    if (total == 1)
                    {
                        progressPtr = &currentProgress;
                    }
                    else
                    {
                        progressPtr = &progressMap[index];
                    }

                    progressPtr->filename = filename;
                    progressPtr->currentFile = index;
                    progressPtr->totalFiles = total;
                    progressPtr->isActive = true;
                }

                ProgressData progressData;
                progressData.downloaded = 0;
                progressData.total = 0;
                progressData.startTime = std::chrono::steady_clock::now();
                progressData.filename = filename;
                progressData.fileIndex = index;
                progressData.totalFiles = total;
                progressData.callback = progressCallback;
                progressData.sharedInfo = progressPtr;
                progressData.cancelled = &cancelled;  // Pass cancelled flag pointer

                curl_easy_reset(curl);
                curl = CreateOptimizedCurl(options);

                curl_easy_setopt(curl, CURLOPT_URL, downloadUrl.c_str());
                curl_easy_setopt(curl, CURLOPT_FOLLOWLOCATION, 1L);
                curl_easy_setopt(curl, CURLOPT_MAXREDIRS, 20L);
                curl_easy_setopt(curl, CURLOPT_SSL_VERIFYPEER, 0L);
                curl_easy_setopt(curl, CURLOPT_SSL_VERIFYHOST, 0L);
                curl_easy_setopt(curl, CURLOPT_HTTPHEADER, headers);
                curl_easy_setopt(curl, CURLOPT_COOKIEFILE, "");
                curl_easy_setopt(curl, CURLOPT_WRITEFUNCTION,
                    static_cast<curl_write_callback>(WriteFile));
                curl_easy_setopt(curl, CURLOPT_WRITEDATA, &out);
                curl_easy_setopt(curl, CURLOPT_XFERINFOFUNCTION, ProgressCallbackInternal);
                curl_easy_setopt(curl, CURLOPT_XFERINFODATA, &progressData);
                curl_easy_setopt(curl, CURLOPT_NOPROGRESS, 0L);

                res = curl_easy_perform(curl);

                curl_slist_free_all(headers);
                curl_easy_cleanup(curl);
                out.close();

                // Mark as completed
                {
                    std::lock_guard<std::mutex> lock(progressMutex);
                    progressPtr->isActive = false;
                }

                if (res != CURLE_OK)
                {
                    result.error = curl_easy_strerror(res);
                    downloading = false;
                    return result;
                }

                std::ifstream check(filepath, std::ios::binary | std::ios::ate);
                result.filesize = (size_t)check.tellg();
                check.close();

                auto elapsed = std::chrono::duration_cast<std::chrono::seconds>(
                    std::chrono::steady_clock::now() - progressData.startTime).count();
                result.speed = (result.filesize / (1024.0 * 1024.0)) / (elapsed > 0 ? elapsed : 1);
                result.filename = filename;
                result.success = true;

                downloading = false;
                return result;
            }

            curl_slist_free_all(headers);
            curl_easy_cleanup(curl);
            result.error = "Unknown error";
            downloading = false;
            return result;
        }
    };

    // Downloader public methods
    Downloader::Downloader()
        : pImpl(new Impl())
    {
    }

    Downloader::~Downloader()
    {
        delete pImpl;
    }

    void Downloader::Initialize()
    {
        curl_global_init(CURL_GLOBAL_ALL);
    }

    void Downloader::Cleanup()
    {
        curl_global_cleanup();
    }

    std::string Downloader::ExtractFileId(const std::string& urlOrId)
    {
        std::regex pattern1("/file/d/([a-zA-Z0-9_-]+)");
        std::smatch match;
        if (std::regex_search(urlOrId, match, pattern1))
            return match[1].str();

        std::regex pattern2("[?&]id=([a-zA-Z0-9_-]+)");
        if (std::regex_search(urlOrId, match, pattern2))
            return match[1].str();

        std::regex pattern3("^([a-zA-Z0-9_-]{25,})$");
        if (std::regex_search(urlOrId, match, pattern3))
            return match[1].str();

        return "";
    }

    DownloadResult Downloader::DownloadFile(const std::string& fileIdOrUrl)
    {
        DownloadOptions options;
        return DownloadFile(fileIdOrUrl, options);
    }

    DownloadResult Downloader::DownloadFile(const std::string& fileIdOrUrl,
        const DownloadOptions& options)
    {
        std::string fileId = ExtractFileId(fileIdOrUrl);
        if (fileId.empty())
        {
            DownloadResult result;
            result.success = false;
            result.error = "Invalid file ID or URL";
            return result;
        }

        return pImpl->DownloadSingle(fileId, 1, 1, options);
    }

    std::vector<DownloadResult> Downloader::DownloadFiles(
        const std::vector<std::string>& fileIdsOrUrls)
    {
        DownloadOptions options;
        return DownloadFiles(fileIdsOrUrls, options);
    }

    std::vector<DownloadResult> Downloader::DownloadFiles(
        const std::vector<std::string>& fileIdsOrUrls,
        const DownloadOptions& options)
    {
        std::vector<DownloadResult> results(fileIdsOrUrls.size());
        std::vector<std::thread> threads;
        std::mutex resultMutex;

        size_t taskIdx = 0;

        while (taskIdx < fileIdsOrUrls.size())
        {
            while (threads.size() >= (size_t)options.maxConcurrent)
            {
                for (auto it = threads.begin(); it != threads.end(); )
                {
                    if (it->joinable())
                    {
                        it->join();
                        it = threads.erase(it);
                    }
                    else
                    {
                        ++it;
                    }
                }
                std::this_thread::sleep_for(std::chrono::milliseconds(100));
            }

            std::string fileId = ExtractFileId(fileIdsOrUrls[taskIdx]);
            if (!fileId.empty())
            {
                threads.emplace_back([this, fileId, taskIdx, &fileIdsOrUrls, &results, &resultMutex, &options]() {
                    DownloadResult result = pImpl->DownloadSingle(fileId, taskIdx + 1,
                        fileIdsOrUrls.size(), options);

                    {
                        std::lock_guard<std::mutex> lock(resultMutex);
                        results[taskIdx] = result;
                    }

                    if (pImpl->completionCallback)
                    {
                        pImpl->completionCallback(result.success, result.filename,
                            result.filesize, result.speed, result.error);
                    }
                    });
            }

            taskIdx++;
        }

        for (auto& t : threads)
        {
            if (t.joinable())
                t.join();
        }

        return results;
    }

    ProgressInfo Downloader::GetProgressInfo() const
    {
        std::lock_guard<std::mutex> lock(pImpl->progressMutex);
        return pImpl->currentProgress;
    }

    ProgressInfo Downloader::GetProgressInfo(int fileIndex) const
    {
        std::lock_guard<std::mutex> lock(pImpl->progressMutex);
        auto it = pImpl->progressMap.find(fileIndex);
        if (it != pImpl->progressMap.end())
        {
            return it->second;
        }
        return ProgressInfo();
    }

    void Downloader::SetProgressCallback(ProgressCallback callback)
    {
        pImpl->progressCallback = callback;
    }

    void Downloader::SetCompletionCallback(CompletionCallback callback)
    {
        pImpl->completionCallback = callback;
    }

    void Downloader::Cancel()
    {
        pImpl->cancelled = true;
    }

    bool Downloader::IsDownloading() const
    {
        return pImpl->downloading;
    }

    // Utils (same as before)
    std::vector<std::string> Utils::LoadUrlsFromFile(const std::string& filepath)
    {
        std::vector<std::string> urls;
        std::ifstream file(filepath);

        if (!file.is_open())
            return urls;

        std::string line;
        while (std::getline(file, line))
        {
            size_t start = line.find_first_not_of(" \t\r\n");
            size_t end = line.find_last_not_of(" \t\r\n");

            if (start != std::string::npos)
            {
                line = line.substr(start, end - start + 1);
                if (!line.empty() && line[0] != '#')
                {
                    urls.push_back(line);
                }
            }
        }

        return urls;
    }

    std::string Utils::FormatSize(size_t bytes)
    {
        std::stringstream ss;
        ss << std::fixed << std::setprecision(2);

        if (bytes < 1024)
            ss << bytes << " B";
        else if (bytes < 1024 * 1024)
            ss << (bytes / 1024.0) << " KB";
        else if (bytes < 1024 * 1024 * 1024)
            ss << (bytes / (1024.0 * 1024.0)) << " MB";
        else
            ss << (bytes / (1024.0 * 1024.0 * 1024.0)) << " GB";

        return ss.str();
    }

    std::string Utils::FormatSpeed(double mbps)
    {
        std::stringstream ss;
        ss << std::fixed << std::setprecision(2) << mbps << " MB/s";
        return ss.str();
    }
}