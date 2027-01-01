// Only ProvCast.ps1 links this file. Keep the actual Schannel transport.
#define nw_cast_discover cast_unused_discover
#define nw_cast_open cast_local_open
#include "../win/cast.cpp"
#undef nw_cast_discover
#undef nw_cast_open

// The UI test requires this export before starting the process. The second
// translation unit must also be present or this test executable cannot link.
extern "C" unsigned cast_local_lounge();
extern "C" __declspec(dllexport) unsigned Norr_Cast_Prov_127_0_0_1_8009_8010() {
    return cast_local_lounge();
}

static constexpr uint32_t test_tv = 0xc0a80128U; // 192.168.1.40

extern "C" bool nw_cast_discover(uint32_t id) {
    const uint32_t frame = frame_id();
    const HWND owner = frame_hwnd();
    if (!id || !frame || !owner) return false;
    on_loop([id, frame, owner] {
        if (frame_for(frame) != owner) return;
        static constexpr char txt[] = "Prov-TV\0Hub\0" "5";
        ask({.kind = ON_CAST, .a = id, .b = 3, .c = test_tv, .d = 8009, .frame = frame},
            "Prov-TV._googlecast._tcp.local.", std::string(txt, sizeof txt - 1));
    });
    return true;
}

extern "C" bool nw_cast_open(uint32_t id, uint32_t ip, uint32_t port) {
    return ip == test_tv && port == 8009 && cast_local_open(id, INADDR_LOOPBACK, port);
}
