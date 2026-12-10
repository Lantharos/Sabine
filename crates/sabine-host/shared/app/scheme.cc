#include "app/scheme.h"

#include <algorithm>
#include <cstdio>
#include <filesystem>
#include <optional>
#include <system_error>
#include <utility>

#include "app/file_range.h"
#include "include/cef_origin_whitelist.h"
#include "include/cef_parser.h"
#include "include/cef_resource_handler.h"

namespace sabine_app {
namespace {

namespace fs = std::filesystem;

constexpr char kScheme[] = "sabine";
constexpr char kAppHost[] = "app";
constexpr char kFileHost[] = "file";
constexpr char kAppOrigin[] = "sabine://app";

bool Contains(const fs::path& root, const fs::path& path) {
  return std::mismatch(root.begin(), root.end(), path.begin(), path.end())
             .first == root.end();
}

std::optional<fs::path> ResolveAppFile(const fs::path& root,
                                       const std::string& path) {
  const std::u8string relative(path.begin() + std::min<size_t>(path.size(), 1),
                               path.end());
  std::error_code error;
  fs::path file = fs::weakly_canonical(root / fs::path(relative), error);
  if (error || !Contains(root, file)) {
    return std::nullopt;
  }
  if (fs::is_directory(file, error)) {
    file = fs::weakly_canonical(file / "index.html", error);
    if (error || !Contains(root, file)) {
      return std::nullopt;
    }
  }
  if (!fs::is_regular_file(file, error)) {
    return std::nullopt;
  }
  return file;
}

std::optional<fs::path> ResolveLocalFile(const std::string& path) {
#if defined(OS_WIN)
  const size_t drive = std::min<size_t>(path.size(), 1);
#else
  const size_t drive = 0;
#endif
  const fs::path file(std::u8string(path.begin() + drive, path.end()));
  std::error_code error;
  if (!file.is_absolute() || !fs::is_regular_file(file, error)) {
    return std::nullopt;
  }
  return file;
}

std::optional<fs::path> ResolveFile(const std::optional<fs::path>& root,
                                    const std::string& url) {
  CefURLParts parts;
  if (!CefParseURL(url, parts)) {
    return std::nullopt;
  }
  const std::string path =
      CefURIDecode(CefString(&parts.path), true,
                   static_cast<cef_uri_unescape_rule_t>(
                       UU_SPACES | UU_URL_SPECIAL_CHARS_EXCEPT_PATH_SEPARATORS))
          .ToString();
  return root ? ResolveAppFile(*root, path) : ResolveLocalFile(path);
}

std::string MimeType(const fs::path& file) {
  const std::u8string suffix = file.extension().u8string();
  const std::string extension(
      suffix.begin() + std::min<size_t>(suffix.size(), 1), suffix.end());
  const std::string mime = CefGetMimeType(extension);
  return mime.empty() ? "application/octet-stream" : mime;
}

class FileHandler : public CefResourceHandler {
 public:
  FileHandler(const std::optional<fs::path>& root, const std::string& reader)
      : root_(root), reader_(reader) {}

  bool Open(CefRefPtr<CefRequest> request,
            bool& handle_request,
            CefRefPtr<CefCallback> callback) override {
    handle_request = true;
    const auto path = ResolveFile(root_, request->GetURL());
    std::error_code error;
    const uint64_t size = path ? fs::file_size(*path, error) : 0;
    if (!path || error) {
      status_ = 404;
      return true;
    }
    size_ = size;
    const auto range =
        RequestedRange(request->GetHeaderByName("Range").ToString(), size);
    if (!range) {
      status_ = 416;
      return true;
    }
    if (!file_.Open(*path, *range)) {
      status_ = 404;
      return true;
    }
    status_ = range->partial ? 206 : 200;
    mime_type_ = MimeType(*path);
    return true;
  }

  void GetResponseHeaders(CefRefPtr<CefResponse> response,
                          int64_t& response_length,
                          CefString& redirect_url) override {
    response->SetStatus(status_);
    CefResponse::HeaderMap headers{{"Accept-Ranges", "bytes"},
                                   {"Cache-Control", "no-cache"}};
    if (status_ == 206) {
      headers.emplace(
          "Content-Range",
          "bytes " + std::to_string(file_.range().start) + "-" +
              std::to_string(file_.range().start + file_.range().length - 1) +
              "/" + std::to_string(size_));
    } else if (status_ == 416) {
      headers.emplace("Content-Range", "bytes */" + std::to_string(size_));
    }
    if (!root_) {
      headers.emplace("Access-Control-Allow-Origin", reader_);
      headers.emplace("Content-Security-Policy", "sandbox");
      headers.emplace("X-Content-Type-Options", "nosniff");
    }
    response->SetHeaderMap(headers);
    response->SetMimeType(file_.is_open() ? mime_type_ : "text/plain");
    response_length =
        file_.is_open() ? static_cast<int64_t>(file_.range().length) : 0;
  }

  bool Skip(int64_t bytes_to_skip,
            int64_t& bytes_skipped,
            CefRefPtr<CefResourceSkipCallback> callback) override {
    if (!file_.SkipToRangeStart(static_cast<uint64_t>(bytes_to_skip))) {
      bytes_skipped = ERR_FAILED;
      return false;
    }
    bytes_skipped = bytes_to_skip;
    return true;
  }

  bool Read(void* data_out,
            int bytes_to_read,
            int& bytes_read,
            CefRefPtr<CefResourceReadCallback> callback) override {
    bytes_read = static_cast<int>(
        file_.Read(data_out, static_cast<size_t>(bytes_to_read)));
    return bytes_read > 0;
  }

  void Cancel() override {}

 private:
  const std::optional<fs::path> root_;
  const std::string reader_;
  FileRangeReader file_;
  int status_ = 404;
  uint64_t size_ = 0;
  std::string mime_type_;
  IMPLEMENT_REFCOUNTING(FileHandler);
};

std::string UrlOrigin(const std::string& url) {
  CefURLParts parts;
  if (!CefParseURL(url, parts)) {
    return std::string();
  }
  const std::string scheme = CefString(&parts.scheme);
  std::string origin = CefString(&parts.origin);
  if ((scheme != "http" && scheme != "https" && scheme != kScheme) ||
      origin.empty()) {
    return std::string();
  }
  if (origin.back() == '/') {
    origin.pop_back();
  }
  return origin;
}

bool FrameMatchesReader(CefRefPtr<CefFrame> frame,
                        CefRefPtr<CefRequest> request,
                        const std::string& reader) {
  if (reader.empty()) {
    return false;
  }
  CefRefPtr<CefFrame> current = frame;
  while (current) {
    const std::string url = current->GetURL().ToString();
    if (!url.empty() && url != "about:blank") {
      return UrlOrigin(url) == reader;
    }
    current = current->GetParent();
  }
  if (request) {
    const std::string origin = request->GetHeaderByName("Origin").ToString();
    if (!origin.empty()) {
      return UrlOrigin(origin) == reader;
    }
    const std::string referrer = request->GetReferrerURL().ToString();
    if (!referrer.empty()) {
      return UrlOrigin(referrer) == reader;
    }
  }
  return false;
}

class FileSchemeHandlerFactory : public CefSchemeHandlerFactory {
 public:
  FileSchemeHandlerFactory(std::optional<fs::path> root, std::string reader)
      : root_(std::move(root)), reader_(std::move(reader)) {}

  CefRefPtr<CefResourceHandler> Create(CefRefPtr<CefBrowser> browser,
                                       CefRefPtr<CefFrame> frame,
                                       const CefString& scheme_name,
                                       CefRefPtr<CefRequest> request) override {
    if (!root_ && !FrameMatchesReader(frame, request, reader_)) {
      return nullptr;
    }
    return new FileHandler(root_, reader_);
  }

 private:
  const std::optional<fs::path> root_;
  const std::string reader_;
  IMPLEMENT_REFCOUNTING(FileSchemeHandlerFactory);
};

std::string DevelopmentOrigin(const std::string& page_url) {
  CefURLParts parts;
  if (!CefParseURL(page_url, parts)) {
    return kAppOrigin;
  }
  const std::string scheme = CefString(&parts.scheme);
  std::string origin = CefString(&parts.origin);
  if ((scheme != "http" && scheme != "https") || origin.empty()) {
    return kAppOrigin;
  }
  if (origin.back() == '/') {
    origin.pop_back();
  }
  return origin;
}

}  // namespace

void RegisterAppScheme(CefRawPtr<CefSchemeRegistrar> registrar) {
  registrar->AddCustomScheme(kScheme, CEF_SCHEME_OPTION_STANDARD |
                                          CEF_SCHEME_OPTION_SECURE |
                                          CEF_SCHEME_OPTION_DISPLAY_ISOLATED |
                                          CEF_SCHEME_OPTION_CORS_ENABLED |
                                          CEF_SCHEME_OPTION_FETCH_ENABLED);
}

namespace {

void Register(CefRefPtr<CefRequestContext> context,
              const char* host,
              CefRefPtr<CefSchemeHandlerFactory> factory) {
  if (context) {
    context->RegisterSchemeHandlerFactory(kScheme, host, factory);
  } else {
    CefRegisterSchemeHandlerFactory(kScheme, host, factory);
  }
}

}  // namespace

void ServeAppFiles(const std::string& root,
                   CefRefPtr<CefRequestContext> context) {
  std::error_code error;
  const fs::path canonical =
      fs::canonical(fs::path(std::u8string(root.begin(), root.end())), error);
  if (error) {
    std::fprintf(stderr, "Sabine CEF: app files are unavailable at %s\n",
                 root.c_str());
    return;
  }
  Register(context, kAppHost,
           new FileSchemeHandlerFactory(canonical, std::string()));
}

void ServeLocalFiles(const std::string& page_url,
                     bool development,
                     CefRefPtr<CefRequestContext> context) {
  const std::string reader =
      development ? DevelopmentOrigin(page_url) : std::string(kAppOrigin);
  if (reader != kAppOrigin) {
    CefAddCrossOriginWhitelistEntry(reader, kScheme, kFileHost, false);
  }
  Register(context, kFileHost,
           new FileSchemeHandlerFactory(std::nullopt, reader));
}

}  // namespace sabine_app
