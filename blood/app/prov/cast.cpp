// Enbart på loopback. DNS-frågorna stoppas här, innan DNS-klienten nås.
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windns.h>
#include <atomic>
#include <condition_variable>
#include <cstdio>
#include <deque>
#include <mutex>
#include <random>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "Fel på rad %d: %s\n", __LINE__, #x); exit(1); } } while (0)
static DNS_SERVICE_BROWSE_REQUEST mockBrowse{};
static DNS_SERVICE_RESOLVE_REQUEST mockResolve{};
static std::atomic<int> searches{}, resolves{}, cancelled{};
static std::atomic<PDNS_RECORDW> burst{};
static std::atomic<DNS_STATUS> resolveStatus{DNS_REQUEST_PENDING};
static DNS_STATUS mock_browse(PDNS_SERVICE_BROWSE_REQUEST request, PDNS_SERVICE_CANCEL) {
    CHECK(request->Version == DNS_QUERY_REQUEST_VERSION1);
    CHECK(!_wcsicmp(request->QueryName, L"_googlecast._tcp.local."));
    mockBrowse = *request;
    ++searches;
    // Hold the worker in Browse while filling its callback queue.
    if (auto record = burst.exchange(nullptr))
        for (int i = 0; i < 513; ++i) request->pBrowseCallback(0, request->pQueryContext, record);
    return DNS_REQUEST_PENDING;
}
static DNS_STATUS mock_resolve(PDNS_SERVICE_RESOLVE_REQUEST request, PDNS_SERVICE_CANCEL) {
    CHECK(request->Version == DNS_QUERY_REQUEST_VERSION1);
    CHECK(!_wcsicmp(request->QueryName, L"TV._googlecast._tcp.local."));
    mockResolve = *request;
    auto status = resolveStatus.exchange(DNS_REQUEST_PENDING);
    ++resolves;
    return status;
}
static DNS_STATUS mock_cancel(PDNS_SERVICE_CANCEL) { ++cancelled; return ERROR_SUCCESS; }
#define DnsServiceBrowse mock_browse
#define DnsServiceBrowseCancel mock_cancel
#define DnsServiceResolve mock_resolve
#define DnsServiceResolveCancel mock_cancel
#define DnsServiceFreeInstance(instance) ((void)(instance))
#undef DnsRecordListFree
#define DnsRecordListFree(record, mode) ((void)(record))
#include "../win/cast.cpp"

static constexpr uint32_t owner = 42;
static HWND hidden;
static bool live = true;
static std::mutex guard;
static std::condition_variable posted;
static std::deque<std::function<void()>> work;
struct Result { Event event; std::string text, more; };
static std::deque<Result> replies;
uint32_t frame_id() { return owner; }
HWND frame_hwnd() { return hidden; }
HWND frame_for(uint32_t id) { return id == owner && live ? hidden : nullptr; }

void on_loop(std::function<void()> job) {
    std::lock_guard g(guard);
    work.push_back(std::move(job));
    posted.notify_one();
}
int64_t ask(Event event, std::string text, std::string more, int64_t) {
    CHECK(event.frame == owner && event.kind == 64);
    replies.push_back({event, std::move(text), std::move(more)});
    return 0;
}
PrivateText::PrivateText(const wchar_t *text, size_t size) { CHECK(!text && !size); }
void ask_web(Event event, std::unique_ptr<PrivateText> text, std::string more) {
    std::string bytes;
    if (text) bytes.assign(text->bytes.begin(), text->bytes.end());
    ask(event, bytes, more);
}
static bool pending(int ms) {
    std::unique_lock g(guard);
    return posted.wait_for(g, std::chrono::milliseconds(ms), [] { return !work.empty(); });
}
static void pump() {
    CHECK(pending(8000));
    std::unique_lock g(guard);
    auto job = std::move(work.front());
    work.pop_front();
    g.unlock();
    job();
}
static Result next(uint32_t id, int status) {
    while (replies.empty()) pump();
    Result result = std::move(replies.front());
    replies.pop_front();
    CHECK(result.event.a == id && result.event.b == status);
    return result;
}
static void until(const std::atomic<int> &counter, int target) {
    const auto end = GetTickCount64() + 5000;
    while (counter < target && GetTickCount64() < end) Sleep(1);
    CHECK(counter == target);
}

static void test_discovery(std::mt19937 &rng) {
    CHECK(!nw_cast_discover(0) && nw_cast_discover(17) && !nw_cast_discover(17));
    until(searches, 1);
    wchar_t name[] = L"TV._googlecast._tcp.local.";
    wchar_t service[] = L"_googlecast._tcp.local.";
    DNS_RECORDW record{};
    record.pName = service;
    record.wType = DNS_TYPE_PTR;
    record.wDataLength = sizeof(record.Data.PTR);
    record.Data.PTR.pNameHost = name;
    record.dwTtl = 5;
    mockBrowse.pBrowseCallback(0, mockBrowse.pQueryContext, &record);
    until(resolves, 1);

    IP4_ADDRESS addr = htonl(0xC0A80A08u);
    wchar_t fn[] = L"fn", md[] = L"md", ca[] = L"ca";
    wchar_t kitchen[] = L" Kök ", model[] = L"Hub", capability[] = L"5";
    PWSTR keys[]{md, ca, fn}, values[]{model, capability, kitchen};
    DNS_SERVICE_INSTANCE item{};
    item.pszInstanceName = name;
    item.ip4Address = &addr;
    item.wPort = 8009;
    item.dwPropertyCount = 3;
    item.keys = keys;
    item.values = values;
    mockResolve.pResolveCompletionCallback(0, mockResolve.pQueryContext, &item);
    auto found = next(17, 3);
    CHECK(found.event.c == 0xC0A80A08u && found.event.d == 8009);
    CHECK(found.text == "TV._googlecast._tcp.local." && found.more == std::string(" Kök \0Hub\0" "5", 12));

    record.dwTtl = 0;
    mockBrowse.pBrowseCallback(0, mockBrowse.pQueryContext, &record);
    CHECK(next(17, 4).text == found.text);
    record.dwTtl = 1;
    mockBrowse.pBrowseCallback(0, mockBrowse.pQueryContext, &record);
    until(resolves, 2);
    nw_cast_close(17);
    until(cancelled, 2);
    mockResolve.pResolveCompletionCallback(0, mockResolve.pQueryContext, &item);
    mockBrowse.pBrowseCallback(0, mockBrowse.pQueryContext, &record);
    CHECK(!pending(20));

    auto announce = [&]() {
        int target = resolves + 1;
        record.dwTtl = 5;
        mockBrowse.pBrowseCallback(0, mockBrowse.pQueryContext, &record);
        until(resolves, target);
    };
    auto publish = [&](uint32_t id) {
        announce();
        mockResolve.pResolveCompletionCallback(0, mockResolve.pQueryContext, &item);
        CHECK(next(id, 3).text == found.text);
    };
    // A refresh supersedes the previous address, even on an immediate
    // failure, bad response or a request still pending when the search ends.
    CHECK(nw_cast_discover(18));
    until(searches, 2);
    for (int i = 0; i < 5; ++i) {
        publish(18);
        if (i == 0) resolveStatus = ERROR_INVALID_DATA;
        announce();
        DNS_SERVICE_INSTANCE invalid = item;
        if (i == 1) mockResolve.pResolveCompletionCallback(ERROR_TIMEOUT, mockResolve.pQueryContext, nullptr);
        if (i == 2) invalid.ip4Address = nullptr;
        if (i == 3) invalid.dwPropertyCount = UINT32_MAX;
        if (i == 2 || i == 3) mockResolve.pResolveCompletionCallback(0, mockResolve.pQueryContext, &invalid);
        CHECK(next(18, 4).text == found.text);
    }
    // A late successful reply to a withdrawn lookup must not resurrect it.
    record.dwTtl = 0;
    mockBrowse.pBrowseCallback(0, mockBrowse.pQueryContext, &record);
    CHECK(next(18, 4).text == found.text);
    until(cancelled, 3);
    mockResolve.pResolveCompletionCallback(0, mockResolve.pQueryContext, &item);
    CHECK(!pending(20));
    nw_cast_close(18);
    until(cancelled, 4);

    // Never truncate a list when the omitted record could be a withdrawal.
    CHECK(nw_cast_discover(19));
    until(searches, 3);
    publish(19);
    std::vector<DNS_RECORDW> list(513);
    for (size_t i = 1; i < list.size(); ++i) list[i - 1].pNext = &list[i];
    list.back() = record;
    list.back().dwTtl = 0;
    mockBrowse.pBrowseCallback(0, mockBrowse.pQueryContext, list.data());
    next(19, -4);

    // Even the first withdrawal over budget must invalidate old data.
    CHECK(nw_cast_discover(20));
    until(searches, 4);
    record.dwTtl = 0;
    for (int i = 0; i < 511; ++i) {
        mockBrowse.pBrowseCallback(0, mockBrowse.pQueryContext, &record);
        CHECK(next(20, 4).text == found.text);
    }
    publish(20);
    record.dwTtl = 0;
    mockBrowse.pBrowseCallback(0, mockBrowse.pQueryContext, &record);
    next(20, -4);

    burst = &record;
    CHECK(nw_cast_discover(21));
    next(21, -4);

    std::string fields;
    CHECK(cast_properties(item, fields) && fields == found.more);
    item.dwPropertyCount = UINT32_MAX;
    CHECK(!cast_properties(item, fields));
    item.dwPropertyCount = 3;
    item.values = nullptr;
    CHECK(!cast_properties(item, fields));
    item.values = values;
    for (int i = 0; i < 5000; ++i) {
        std::wstring random(rng() % 600, L'x');
        for (auto &ch : random) ch = (wchar_t)rng();
        values[2] = random.data();
        fields.clear();
        if (cast_properties(item, fields)) {
            CHECK(std::count(fields.begin(), fields.end(), '\0') == 2);
            CHECK(fields.size() <= 3 * 255 + 2);
        }
    }
}

static void test_tls(std::mt19937 &rng, uint16_t port) {
    constexpr uint32_t ip = INADDR_LOOPBACK;
    CHECK(!nw_cast_open(0, ip, port) && !nw_cast_open(51, ip, 0) && !nw_cast_open(51, ip, 65536));
    CHECK(nw_cast_open(51, ip, port) && !nw_cast_open(51, ip, port));
    uint8_t x = 1;
    CHECK(!nw_cast_send(51, &x, 1));
    next(51, 1);
    CHECK(!nw_cast_send(51, nullptr, 1) && !nw_cast_send(51, &x, 0) && !nw_cast_send(51, &x, 65541));
    for (unsigned i = 0; i < 24; ++i) {
        std::string message(i == 0 ? 65540 : 1 + rng() % 65540, '\0');
        for (auto &byte : message) byte = (char)rng();
        CHECK(nw_cast_send(51, (const uint8_t *)message.data(), message.size()));
        std::string received;
        while (received.size() < message.size()) {
            auto chunk = next(51, 2);
            CHECK(!chunk.text.empty() && chunk.text.size() <= 16384);
            received += chunk.text;
            if (i == 0) CHECK(!pending(5));
            nw_cast_more(51);
            nw_cast_more(51);
        }
        CHECK(received == message);
    }
    CHECK(nw_cast_send(51, &x, 1));
    CHECK(pending(5000));
    nw_cast_close(51);
    CHECK(!nw_cast_send(51, &x, 1));
    CHECK(nw_cast_open(51, ip, port));
    pump(); // sent block from the previous stream must disappear
    CHECK(replies.empty());
    live = false;
    pump();
    live = true;
    CHECK(replies.empty() && !nw_cast_send(51, &x, 1));
    nw_cast_close(51);
}

static void malformed(std::mt19937 &rng) {
    SOCKET listener = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    CHECK(listener != INVALID_SOCKET);
    sockaddr_in local{};
    local.sin_family = AF_INET;
    local.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int size = sizeof(local);
    CHECK(!bind(listener, (const sockaddr *)&local, size) && !getsockname(listener, (sockaddr *)&local, &size));
    CHECK(!listen(listener, 4));
    for (int round = 0; round < 32; ++round) {
        CHECK(nw_cast_open(55, INADDR_LOOPBACK, ntohs(local.sin_port)));
        SOCKET peer = accept(listener, nullptr, nullptr);
        CHECK(peer != INVALID_SOCKET);
        DWORD ms = 5000;
        CHECK(!setsockopt(peer, SOL_SOCKET, SO_RCVTIMEO, (const char *)&ms, sizeof ms));
        char buf[8192];
        CHECK(recv(peer, buf, sizeof buf, 0) > 0);
        for (auto &ch : buf) ch = (char)rng();
        if (round == 0) {
            nw_cast_close(55);
            CHECK(recv(peer, buf, sizeof buf, 0) <= 0);
        } else {
            CHECK(send(peer, buf, 1 + rng() % sizeof buf, 0) > 0);
            shutdown(peer, SD_SEND);
            next(55, -2);
        }
        closesocket(peer);
    }
    closesocket(listener);
}
int main(int argc, char **argv) {
    CHECK(argc == 3);
    WSADATA data{};
    CHECK(!WSAStartup(MAKEWORD(2, 2), &data));
    hidden = CreateWindowExW(0, L"STATIC", L"", WS_OVERLAPPEDWINDOW, 0, 0, 1, 1, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    CHECK(hidden);
    std::mt19937 rng((unsigned)strtoul(argv[1], nullptr, 10));
    auto port = (uint16_t)strtoul(argv[2], nullptr, 10);
    test_discovery(rng);
    test_tls(rng, port);
    malformed(rng);
    CHECK(nw_cast_open(56, INADDR_LOOPBACK, port));
    nw_cast_close(0);
    CHECK(!nw_cast_open(57, INADDR_LOOPBACK, port) && !nw_cast_discover(58));
    while (pending(100)) pump();
    CHECK(replies.empty());
    DestroyWindow(hidden);
    WSACleanup();
    puts("Cast via Schannel på loopback, avbrott, flödeskontroll, fel, DNS-SD med syntetiska poster och 5 000 slumpfall godkända.");
}
