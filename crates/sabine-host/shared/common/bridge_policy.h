#ifndef SABINE_BRIDGE_POLICY_H_
#define SABINE_BRIDGE_POLICY_H_

#include <string>
#include <utility>
#include <random>
#include <sstream>
#include <iomanip>
#include <vector>
#include "include/cef_parser.h"
#include "include/cef_values.h"

namespace sabine_bridge {
// Asks a renderer to announce itself to the browser, which moves renderers of a
// shared runtime into the cgroup of the app they draw for.
constexpr char kReportRendererKey[] = "reportRenderer";
constexpr char kRendererMessage[] = "sabine.renderer";

inline std::string UniqueToken() {
  std::random_device random;
  std::ostringstream token;
  for (int index = 0; index < 4; ++index) {
    token << std::hex << std::setfill('0') << std::setw(8)
          << static_cast<uint32_t>(random());
  }
  return token.str();
}

inline std::string TrustedHtmlUrl(CefRefPtr<CefDictionaryValue> policy,
                                  const std::string& html) {
  return policy->GetString("htmlPrefix").ToString() +
         CefBase64Encode(html.data(), html.size()).ToString();
}

inline std::string Origin(const std::string& url) {
  CefURLParts parts;
  if (!CefParseURL(url, parts))
    return "";
  const std::string scheme = CefString(&parts.scheme);
  if (scheme != "http" && scheme != "https")
    return "";
  return CefString(&parts.origin);
}

inline bool MatchesOrigin(const std::string& origin,
                          CefRefPtr<CefListValue> allowed) {
  if (origin.empty() || !allowed)
    return false;
  for (size_t index = 0; index < allowed->GetSize(); ++index) {
    const std::string candidate = allowed->GetString(index);
    CefURLParts parts;
    if (!CefParseURL(candidate, parts))
      continue;
    const std::string scheme = CefString(&parts.scheme);
    if (scheme != "http" && scheme != "https")
      continue;
    const std::string path = CefString(&parts.path);
    if ((path.empty() || path == "/") && CefString(&parts.query).empty() &&
        CefString(&parts.fragment).empty() &&
        CefString(&parts.username).empty() &&
        CefString(&parts.password).empty() &&
        CefString(&parts.origin).ToString() == origin)
      return true;
  }
  return false;
}

inline bool AllowsDocument(CefRefPtr<CefDictionaryValue> policy,
                           const std::string& url) {
  if (!policy || !policy->GetBool("enabled"))
    return false;
  for (const char* key : {"htmlPrefix", "documentPrefix"}) {
    const std::string prefix = policy->GetString(key);
    if (!prefix.empty() && url.rfind(prefix, 0) == 0)
      return true;
  }
  return MatchesOrigin(Origin(url), policy->GetList("origins"));
}

inline bool MatchesSecurityOrigin(CefRefPtr<CefDictionaryValue> policy,
                                  const std::string& url,
                                  const std::string& security_origin) {
  const auto origin = Origin(url);
  return origin.empty() ? AllowsDocument(policy, url)
                        : origin == Origin(security_origin);
}

inline bool AllowsCommand(CefRefPtr<CefDictionaryValue> policy,
                          const std::string& url,
                          const std::string& command) {
  if (!policy || !policy->GetBool("enabled"))
    return false;
  if (AllowsDocument(policy, url))
    return true;
  auto origins = policy->GetDictionary("commandOrigins");
  return origins && MatchesOrigin(Origin(url), origins->GetList(command));
}

inline bool ExposesBridge(CefRefPtr<CefDictionaryValue> policy,
                          const std::string& url) {
  if (!policy || !policy->GetBool("enabled"))
    return false;
  if (AllowsDocument(policy, url))
    return true;
  auto origins = policy->GetDictionary("commandOrigins");
  if (!origins)
    return false;
  const std::string origin = Origin(url);
  if (origin.empty())
    return false;
  CefDictionaryValue::KeyList commands;
  origins->GetKeys(commands);
  for (const auto& command : commands) {
    if (MatchesOrigin(origin, origins->GetList(command)))
      return true;
  }
  return false;
}

inline std::vector<std::string> Strings(CefRefPtr<CefDictionaryValue> policy,
                                        const char* key) {
  std::vector<std::string> strings;
  auto values = policy ? policy->GetList(key) : nullptr;
  if (values) {
    for (size_t index = 0; index < values->GetSize(); ++index) {
      strings.push_back(values->GetString(index));
    }
  }
  return strings;
}

inline std::vector<std::string> Commands(CefRefPtr<CefDictionaryValue> policy) {
  return Strings(policy, "commands");
}

inline std::vector<std::string> CommandsFor(
    CefRefPtr<CefDictionaryValue> policy,
    const std::string& url) {
  std::vector<std::string> commands;
  for (auto& command : Commands(policy)) {
    if (AllowsCommand(policy, url, command))
      commands.push_back(std::move(command));
  }
  return commands;
}
}  // namespace sabine_bridge
#endif
