// Between Smooth and the drivers of BatteryHub: one look at all devices, as JSON.
// How long a level counts follows PollWithRetry and OnResults in BatteryHub's main.cpp, without the alerts and the history.
#include "battery_history.h"
#include "battery_state.h"
#include "device_prefs.h"
#include "devices.h"
#include "drivers/drivers.h"
#include "drivers/logitech_g435_0acb.h"
#include "report.h"

#include <algorithm>
#include <atomic>
#include <cwchar>

namespace {
// How often to look, which is as often as BatteryHub lets anyone choose. A device that was put on its charger should show that soon. It has to be longer than AWAY in platform/batteryhub.rs.
constexpr unsigned kLookMs = 30 * 1000;
// How long a level counts is reckoned with the minute BatteryHub has between two looks.
constexpr unsigned kPollMs = 60 * 1000;
std::atomic<bool> g_duringAudio{ false };

struct Entry {
    DeviceStatus st;
    battery_state::Reading reading;
    ULONGLONG lastSeen = 0;
    int missed = 0;
};
std::map<std::wstring, Entry> g_entries;
battery_state::ChargeSmoother g_smoother;
size_t g_count = 0;

// The G435 only tells its voltage, and the table of its driver is that of any battery: below 3.8 V it promises too much. This one was
// measured while a G435 ran until it switched itself off: github.com/minchiki/g435-hub (MIT), docs/battery.md.
int G435Percent(int mv) {
    static constexpr int kTable[][2] = { { 4200, 100 }, { 4150, 95 }, { 4100, 90 }, { 4050, 85 }, { 4000, 80 }, { 3950, 75 }, { 3900, 70 }, { 3850, 62 },
                                         { 3800, 55 },  { 3750, 41 }, { 3720, 34 }, { 3705, 29 }, { 3700, 27 }, { 3690, 17 }, { 3675, 11 }, { 3650, 9 },
                                         { 3600, 7 },   { 3550, 5 },  { 3500, 4 },  { 3450, 2 },  { 3400, 1 },  { 3300, 0 } };
    if (mv >= kTable[0][0]) return 100;
    for (size_t i = 1; i < std::size(kTable); i++) {
        const auto& [v, p] = kTable[i];
        const auto& [above, most] = kTable[i - 1];
        if (mv >= v) return p + ((most - p) * (mv - v) + (above - v) / 2) / (above - v);
    }
    return 0;
}

// Nor does it tell that it is charging. Its driver notices a jump between two readings, which are 15 minutes apart, and so not one that
// was on its charger before. Without a charger the voltage only falls, by more than 15 mV from one reading to the next at most at the end.
class G435Charge {
    int last_ = 0, low_ = 0, peak_ = 0;
    bool charging_ = false;

public:
    // The same reading comes again and again until there is a new one. 0 when the headset is off.
    bool Observe(int mv) {
        if (mv == last_) return charging_;
        const bool first = !last_;
        last_ = mv;
        if (!mv) return charging_ = false;
        if (first) low_ = mv;
        if (charging_) {
            peak_ = std::max(peak_, mv);
            if (mv < peak_ - 15) {
                charging_ = false;
                low_ = mv;
            }
        } else {
            low_ = std::min(low_, mv);
            // In use, even a full one stays below 4.16 V.
            charging_ = mv - low_ >= 45 || (first && mv >= 4160);
            peak_ = mv;
        }
        return charging_;
    }
};
G435Charge g_g435;

bool Silent(const DeviceStatus& s) {
    return !s.rawReportPolicy && !s.retryAfterMs && s.connected && !s.asleep && s.percent < 0 && s.levelText.empty() &&
           _wcsicmp(s.key.c_str(), G435Acb::kDeviceKey) != 0;
}

// A receiver that is busy can miss a question. It is asked once more then.
DevicePollSnapshot Look() {
    DevicePollSnapshot first = PollDevicesSnapshot();
    const bool again = first.devices.size() < g_count || std::any_of(first.devices.begin(), first.devices.end(), Silent);
    if (again) {
        Sleep(250);
        DevicePollSnapshot second = PollDevicesSnapshot();
        battery_state::MergeRetry(second, first);
        first = std::move(second);
    }
    g_count = first.devices.size();
    return first;
}

// Returns how long to wait until the next look.
unsigned Apply(DevicePollSnapshot& poll) {
    auto& all = poll.devices;
    all.erase(std::remove_if(all.begin(), all.end(), [](const DeviceStatus& s) { return s.unsupported; }), all.end());
    unsigned next = kLookMs;
    const ULONGLONG now = GetTickCount64();
    std::set<std::wstring> seen, live;
    for (auto& s : all) {
        if (s.key == G435Acb::kDeviceKey && (s.millivolts || !s.connected)) {
            if (s.millivolts) s.percent = G435Percent(s.millivolts);
            s.charging |= g_g435.Observe(s.millivolts);
            // At 4.2 V it is charged for a good while longer, so that does not mean it is full.
            s.chargeKnown = s.charging;
        }
        g_smoother.Apply(s, now);
        auto found = g_entries.find(s.key);
        const bool known = found != g_entries.end();
        const bool ambiguous = s.transportSlot >= 0 && std::any_of(g_entries.begin(), g_entries.end(), [&](const auto& e) {
            return battery_state::AmbiguousSlot(s, e.second.reading);
        });
        if (ambiguous) {
            poll.slotOutcomes[{ s.transportId, s.transportSlot }] = BatteryOutcome::QueryFailed;
            continue;
        }
        if (known && !battery_state::CanApply(s, found->second.reading)) {
            const auto& r = found->second.reading;
            poll.slotOutcomes[{ r.transport, r.slot }] = BatteryOutcome::QueryFailed;
            continue;
        }
        if (s.retryAfterMs) {
            // The level may still be wrong. What was there before stays until the next look.
            next = std::min(next, std::max(1000u, s.retryAfterMs));
            s.percent = -1;
        }
        auto& e = g_entries[s.key];
        if (s.rawReportPolicy && !battery_state::Confirmed(s)) {
            auto prior = poll.priorReports.find(s.cacheIdentity);
            if (prior != poll.priorReports.end()) battery_state::Observe(e.reading, prior->second, now);
        }
        battery_state::Observe(e.reading, s, now);
        e.st = s;
        e.lastSeen = now;
        e.missed = 0;
        seen.insert(s.key);
        if (s.connected && !s.asleep && s.percent >= 0 && s.name.find(L"wireless device") == std::wstring::npos) live.insert(s.name);
    }
    for (auto it = g_entries.begin(); it != g_entries.end();) {
        auto& e = it->second;
        if (seen.count(it->first)) {
            ++it;
            continue;
        }
        using battery_state::MissingAction;
        const auto missing = battery_state::Missing(e.st, e.reading, poll, e.lastSeen, now, kPollMs, live.count(e.st.name) != 0);
        if (missing == MissingAction::KeepBound) {
            battery_state::MarkMissing(e.st, battery_state::MissingOutcome(e.reading, poll));
        } else if (missing == MissingAction::KeepGrace) {
            if (++e.missed >= 2 * (int)(kPollMs / kLookMs)) {
                e.st.percent = -1;
                e.st.asleep = true;
            }
        } else {
            it = g_entries.erase(it);
            continue;
        }
        ++it;
    }
    return next;
}

std::string Quoted(const std::wstring& w) {
    std::string s, out = "\"";
    if (int n = WideCharToMultiByte(CP_UTF8, 0, w.c_str(), (int)w.size(), nullptr, 0, nullptr, nullptr)) {
        s.resize(n);
        WideCharToMultiByte(CP_UTF8, 0, w.c_str(), (int)w.size(), s.data(), n, nullptr, nullptr);
    }
    for (unsigned char c : s) {
        if (c == '"' || c == '\\') {
            out += '\\';
            out += (char)c;
        } else if (c < 0x20) {
            char hex[8];
            snprintf(hex, sizeof(hex), "\\u%04x", c);
            out += hex;
        } else {
            out += (char)c;
        }
    }
    return out + "\"";
}

const char* Kind(DeviceKind kind) {
    switch (kind) {
        case DeviceKind::Headset: return "headset";
        case DeviceKind::Mouse: return "mouse";
        case DeviceKind::Touchpad: return "touchpad";
        case DeviceKind::Keyboard: return "keyboard";
        case DeviceKind::Gamepad: return "gamepad";
        case DeviceKind::Phone: return "phone";
        case DeviceKind::Speaker: return "speaker";
        default: return "other";
    }
}

// On one line, with the names that BatteryHub uses in its status.json.
std::string Json() {
    std::string out = "{\"devices\":[";
    const ULONGLONG now = GetTickCount64();
    bool more = false;
    for (const auto& [key, e] : g_entries) {
        const auto v = battery_state::Resolve(e.st, e.reading, now, kPollMs, true);
        out += more ? ",{" : "{";
        more = true;
        char id[10];
        snprintf(id, sizeof(id), "%04x:%04x", e.st.vid, e.st.pid);
        out += "\"id\":\"" + std::string(id) + "\",\"key\":" + Quoted(key) + ",\"name\":" + Quoted(e.st.name) + ",\"kind\":\"" + Kind(e.st.kind) + "\",\"via\":" + Quoted(e.st.via) +
               ",\"percent\":" + std::to_string(v.percent) + ",\"millivolts\":" + std::to_string(e.st.millivolts) + ",\"charging\":" + (v.charging && !v.full ? "true" : "false") + ",\"connected\":" + (e.st.connected ? "true" : "false") + "}";
    }
    return out + "]}";
}
}  // namespace

// What the drivers want from the rest of BatteryHub.
namespace device_prefs {
bool G435ReadDuringAudio() { return g_duringAudio; }
}  // namespace device_prefs
namespace battery_history {
const std::set<std::wstring>& KeysAtStartup() {
    static const std::set<std::wstring> none;
    return none;
}
}  // namespace battery_history
namespace report {
std::wstring DumpExtras() { return {}; }
}  // namespace report

extern "C" {
// Valid until the next call. Empty when something went wrong. Only one thread may ask.
const char* drivers_look(bool duringAudio, unsigned* next) {
    static std::string text;
    *next = kLookMs;
    try {
        g_duringAudio = duringAudio;
        auto poll = Look();
        *next = Apply(poll);
        text = Json();
    } catch (...) {
        text.clear();
    }
    return text.c_str();
}
// For the tests: what a reading of a G435 means. 0 starts over.
int drivers_g435(int mv, bool* charging) {
    static G435Charge charge;
    *charging = charge.Observe(mv);
    return G435Percent(mv);
}
// For how long nobody has touched anything, controllers included.
unsigned drivers_idle() {
    LASTINPUTINFO i = { sizeof(i) };
    DWORD last = GetLastInputInfo(&i) ? i.dwTime : GetTickCount();
    const DWORD pad = LastGamepadActivityTick();
    if (pad && (LONG)(pad - last) > 0) last = pad;
    return GetTickCount() - last;
}
void drivers_stop() {
    try {
        ShutdownDevices();
    } catch (...) {
    }
}
}
