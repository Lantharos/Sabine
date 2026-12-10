#include "osr/input/intercept.h"

#include <cctype>
#include <cmath>
#include <vector>

#include "include/base/cef_build.h"
#include "osr/common/strings.h"
#include "osr/input/key_codes.h"

namespace {

int AcceleratorKeyCode(const std::string& key) {
  if (key == "Plus" || key == "Equal") {
    return sabine_osr::kKeyCodeEquals;
  }
  if (key == "Minus") {
    return sabine_osr::kKeyCodeMinus;
  }
  return sabine_osr::KeyCodeForName(key);
}

std::string ToLowerAscii(std::string value) {
  for (char& c : value) {
    c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
  }
  return value;
}

std::string NormalizeShortcutKey(std::string key) {
  key = ToLowerAscii(std::move(key));
  if (key.rfind("key", 0) == 0 && key.size() == 4) {
    return key.substr(3);
  }
  if (key == " " || key == "space") {
    return "space";
  }
  return key;
}

uint32_t PlatformPrimaryModifier() {
#if defined(OS_MAC)
  return kGuestModCommand;
#else
  return kGuestModControl;
#endif
}

bool ParseAccelerator(const std::string& accelerator,
                      uint32_t* required_mods,
                      std::string* required_key) {
  *required_mods = 0;
  required_key->clear();
  if (accelerator.empty()) {
    return false;
  }
  std::string token;
  std::vector<std::string> parts;
  for (size_t i = 0; i <= accelerator.size(); ++i) {
    if (i == accelerator.size() || accelerator[i] == '+') {
      if (!token.empty()) {
        parts.push_back(token);
        token.clear();
      }
      continue;
    }
    token += accelerator[i];
  }
  if (parts.empty()) {
    return false;
  }
  *required_key = NormalizeShortcutKey(parts.back());
  parts.pop_back();
  if (required_key->empty()) {
    return false;
  }
  for (const std::string& part : parts) {
    const std::string mod = ToLowerAscii(part);
    if (mod == "primary") {
      *required_mods |= PlatformPrimaryModifier();
    } else if (mod == "control" || mod == "ctrl") {
      *required_mods |= kGuestModControl;
    } else if (mod == "meta" || mod == "command" || mod == "cmd") {
      *required_mods |= kGuestModCommand;
    } else if (mod == "alt" || mod == "option") {
      *required_mods |= kGuestModAlt;
    } else if (mod == "shift") {
      *required_mods |= kGuestModShift;
    } else {
      return false;
    }
  }
  return true;
}

}  // namespace

std::vector<InterceptedShortcut> ParseInterceptedShortcuts(
    const std::vector<std::string>& shortcuts) {
  std::vector<InterceptedShortcut> parsed;
  parsed.reserve(shortcuts.size());
  for (const std::string& accelerator : shortcuts) {
    InterceptedShortcut shortcut;
    if (ParseAccelerator(accelerator, &shortcut.modifiers, &shortcut.key)) {
      shortcut.accelerator = accelerator;
      parsed.push_back(std::move(shortcut));
    }
  }
  return parsed;
}

const std::string* MatchInterceptedShortcut(
    const std::vector<InterceptedShortcut>& shortcuts,
    const std::string& key,
    uint32_t modifiers) {
  const std::string normalized_key = NormalizeShortcutKey(key);
  const uint32_t pressed = modifiers & kGuestModMask;
  for (const InterceptedShortcut& shortcut : shortcuts) {
    if (shortcut.key == normalized_key && shortcut.modifiers == pressed) {
      return &shortcut.accelerator;
    }
  }
  return nullptr;
}

std::vector<KeyChord> ParseKeyChords(
    const std::vector<std::string>& accelerators) {
  std::vector<KeyChord> chords;
  for (const std::string& accelerator : accelerators) {
    std::vector<std::string> parts = sabine_osr::Split(accelerator, '+');
    if (parts.empty()) {
      continue;
    }
    KeyChord chord{0, AcceleratorKeyCode(parts.back()), accelerator};
    parts.pop_back();
    for (const std::string& modifier : parts) {
      if (modifier == "Control") {
        chord.modifiers |= kGuestModControl;
      } else if (modifier == "Alt") {
        chord.modifiers |= kGuestModAlt;
      } else if (modifier == "Shift") {
        chord.modifiers |= kGuestModShift;
      } else if (modifier == "Meta") {
        chord.modifiers |= kGuestModCommand;
      }
    }
    if (chord.key_code != 0) {
      chords.push_back(std::move(chord));
    }
  }
  return chords;
}

const KeyChord* MatchKeyChord(const std::vector<KeyChord>& chords,
                              uint32_t modifiers,
                              int key_code) {
  for (const KeyChord& chord : chords) {
    if (chord.key_code == key_code &&
        chord.modifiers == (modifiers & kGuestModMask)) {
      return &chord;
    }
  }
  return nullptr;
}

bool IsPredominantlyHorizontalWheel(double delta_x, double delta_y) {
  const double abs_x = std::fabs(delta_x);
  const double abs_y = std::fabs(delta_y);
  return abs_x > 0.75 && abs_x >= abs_y * 0.9;
}
