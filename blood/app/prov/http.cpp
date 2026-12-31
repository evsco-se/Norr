// En liten server i samma process, med enbart loopback och syntetiska data.
// Inga externa tjänster, konfigurationsfiler eller modeller används.
#include <winsock2.h>
#include <ws2tcpip.h>
#include "../win/http.cpp"
#include <condition_variable>
#include <cstdio>
#include <deque>
#include <mutex>
#include <random>

static constexpr uint32_t owner = 42;
static HWND hidden;
static bool live = true;
static std::mutex lock;
static std::condition_variable posted;
static std::deque<std::function<void()>> work;
struct Result { Event event; std::vector<uint8_t> bytes; };
static std::deque<Result> replies;

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "Fel på rad %d: %s\n", __LINE__, #x); exit(1); } } while (0)
#define BYTES(t) (const uint8_t *)(t).data(), (t).size()

uint32_t frame_id() { return owner; }
HWND frame_hwnd() { return hidden; }
HWND frame_for(uint32_t id) { return id == owner && live ? hidden : nullptr; }

void on_loop(std::function<void()> job) {
    std::lock_guard guard(lock);
    work.push_back(std::move(job));
    posted.notify_one();
}

// Testets motsvarighet till fönsterkön. HTTP delar upp binärdata, även U+0000.
PrivateText::PrivateText(const wchar_t *text, size_t size) { CHECK(!text && !size); }
void ask_web(Event event, std::unique_ptr<PrivateText> text, std::string source) {
    CHECK(event.frame == owner && event.kind == 63 && source.empty());
    replies.push_back({event, text ? text->bytes : std::vector<uint8_t>{}});
}

static bool pending(int ms) {
    std::unique_lock guard(lock);
    return posted.wait_for(guard, std::chrono::milliseconds(ms), [] { return !work.empty(); });
}

static void pump() {
    CHECK(pending(5000));
    std::unique_lock guard(lock);
    auto job = std::move(work.front());
    work.pop_front();
    guard.unlock();
    job();
}

static Result next(uint32_t id) {
    if (replies.empty()) pump();
    CHECK(!replies.empty() && replies.front().event.a == id);
    Result result = std::move(replies.front());
    replies.pop_front();
    CHECK(result.bytes.size() <= 8192 && result.event.c == !result.bytes.empty());
    return result;
}

static void idle(uint32_t id) {
    const auto end = GetTickCount64() + 5000;
    while (nw_http_active(id) && GetTickCount64() < end) Sleep(2);
    CHECK(!nw_http_active(id));
}

struct Server {
    SOCKET listener = INVALID_SOCKET, peer = INVALID_SOCKET;
    uint16_t port = 0;
    std::string host = "127.0.0.1";
    ~Server() {
        if (peer != INVALID_SOCKET) closesocket(peer);
        if (listener != INVALID_SOCKET) closesocket(listener);
    }
    bool open(bool ipv6 = false) {
        listener = socket(ipv6 ? AF_INET6 : AF_INET, SOCK_STREAM, IPPROTO_TCP);
        if (listener == INVALID_SOCKET) return false;
        if (ipv6) {
            sockaddr_in6 addr{};
            addr.sin6_family = AF_INET6;
            addr.sin6_addr = in6addr_loopback;
            int n = sizeof addr;
            if (bind(listener, (const sockaddr *)&addr, n) || getsockname(listener, (sockaddr *)&addr, &n)) return false;
            host = "[::1]";
            port = ntohs(addr.sin6_port);
        } else {
            sockaddr_in addr{};
            addr.sin_family = AF_INET;
            addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
            int n = sizeof addr;
            if (bind(listener, (const sockaddr *)&addr, n) || getsockname(listener, (sockaddr *)&addr, &n)) return false;
            port = ntohs(addr.sin_port);
        }
        return !listen(listener, 4);
    }
    bool connected(int ms) {
        fd_set read;
        FD_ZERO(&read);
        FD_SET(listener, &read);
        timeval timeout{ms / 1000, (ms % 1000) * 1000};
        return select(0, &read, nullptr, nullptr, &timeout) == 1;
    }
    // Samma fristående TCP-prov som i scripts/ai.rs. Windows kan tillåta
    // bind på ::1 men blockera själva anslutningen. Pröva exakt samma port.
    bool ipv6_available() {
        sockaddr_in6 addr{};
        int len = sizeof addr;
        CHECK(!getsockname(listener, (sockaddr *)&addr, &len));
        CHECK(addr.sin6_family == AF_INET6 && IN6_IS_ADDR_LOOPBACK(&addr.sin6_addr));
        SOCKET probe = socket(AF_INET6, SOCK_STREAM, IPPROTO_TCP);
        CHECK(probe != INVALID_SOCKET);
        u_long nonblocking = 1;
        CHECK(!ioctlsocket(probe, FIONBIO, &nonblocking));
        int error = connect(probe, (const sockaddr *)&addr, len) ? WSAGetLastError() : 0;
        if (error == WSAEWOULDBLOCK) {
            fd_set writable, failed;
            FD_ZERO(&writable);
            FD_ZERO(&failed);
            FD_SET(probe, &writable);
            FD_SET(probe, &failed);
            timeval timeout{2, 0};
            int n = select(0, nullptr, &writable, &failed, &timeout);
            CHECK(n >= 0);
            if (!n) error = WSAETIMEDOUT;
            else {
                int bytes = sizeof error;
                CHECK(!getsockopt(probe, SOL_SOCKET, SO_ERROR, (char *)&error, &bytes));
                CHECK(error || FD_ISSET(probe, &writable));
            }
        }
        if (error) {
            closesocket(probe);
            fprintf(stderr, "IPv6-provet utgår. TCP till ::1 är inte tillgängligt trots lyckad bind (Winsock %d).\n", error);
            return false;
        }
        CHECK(connected(2000));
        SOCKET accepted = accept(listener, nullptr, nullptr);
        CHECK(accepted != INVALID_SOCKET);
        closesocket(accepted);
        closesocket(probe);
        return true;
    }
    bool start(uint32_t id, const std::string &path, const std::string &headers, const std::string &body, uint32_t timeout = 120000) {
        return nw_http(id, BYTES(host), port, BYTES(path), false, BYTES(headers), BYTES(body), timeout);
    }
    std::string request(const std::string &payload) {
        CHECK(connected(5000));
        peer = accept(listener, nullptr, nullptr);
        CHECK(peer != INVALID_SOCKET);
        DWORD ms = 5000;
        CHECK(!setsockopt(peer, SOL_SOCKET, SO_RCVTIMEO, (const char *)&ms, sizeof ms));
        std::string data;
        size_t split;
        for (;;) {
            split = data.find("\r\n\r\n");
            if (split != std::string::npos && data.size() >= split + 4 + payload.size()) break;
            char buf[4096];
            int n = recv(peer, buf, sizeof buf, 0);
            CHECK(n > 0 && data.size() < 1024 * 1024);
            data.append(buf, n);
        }
        CHECK(data.substr(split + 4) == payload);
        data.resize(split + 2);
        for (auto &ch : data) if ('A' <= ch && ch <= 'Z') ch += 'a' - 'A';
        CHECK(data.find("\r\ncookie:") == std::string::npos && data.find("\r\nproxy-authorization:") == std::string::npos);
        return data;
    }
    void reply(const std::string &status, const std::string &body) {
        std::string response = "HTTP/1.1 " + status + "\r\nConnection: close\r\nContent-Length: " + std::to_string(body.size()) + "\r\n\r\n" + body;
        size_t done = 0;
        while (done != response.size()) {
            int n = send(peer, response.data() + done, (int)(response.size() - done), 0);
            CHECK(n > 0);
            done += n;
        }
        shutdown(peer, SD_SEND);
    }
};

static const std::string headers = "Content-Type: application/json\r\nAccept: application/json\r\nAuthorization: Bearer synthetic\r\n";

static void response(uint32_t id, int status, const std::string &expected) {
    std::string bytes;
    for (;;) {
        auto result = next(id);
        CHECK(result.event.b == status);
        if (!result.event.c) break;
        bytes.append(result.bytes.begin(), result.bytes.end());
        CHECK(bytes.size() <= expected.size() && !pending(2));
        nw_http_more(id);
    }
    CHECK(bytes == expected);
    idle(id);
}

static void positive(std::mt19937 &rng, uint32_t id, bool ipv6) {
    Server server;
    if (!server.open(ipv6)) {
        CHECK(ipv6);
        puts("IPv6-loopback är inte tillgänglig.");
        return;
    }
    if (ipv6 && !server.ipv6_available()) return;
    std::string post = id % 2 ? "{\"model\":\"demo\",\"messages\":[{\"role\":\"user\",\"content\":\"räksmörgås\"}]}" : "";
    const std::string path = post.empty() ? "/v1/models" : "/v1/chat/completions";
    CHECK(server.start(id, path, headers, post) && nw_http_active(id));
    CHECK(!server.start(id, path, headers, post));
    nw_http_more(id); // ingen väntande bit får tillstånd i förväg
    auto request = server.request(post);
    CHECK(request.starts_with((post.empty() ? "get " : "post ") + path + " "));
    CHECK(request.find("\r\nauthorization: bearer synthetic\r\n") != std::string::npos);
    std::string body(id == 1 ? 0 : 16385 + rng() % 8192, 0);
    for (auto &byte : body) byte = (char)rng();
    server.reply("200 OK", body);
    response(id, 200, body);
}

static void errors() {
    for (int code : {307, 401, 503}) {
        Server server;
        CHECK(server.open() && server.start(code, "/v1/models", headers, ""));
        server.request("");
        server.reply(std::to_string(code) + " Failure" + (code == 307 ? "\r\nLocation: /other" : ""), "synthetic private echo");
        response(code, code, "");
        CHECK(!server.connected(20));
    }
    Server slow;
    CHECK(slow.open() && slow.start(93, "/v1/models", headers, "", 500));
    slow.request("");
    auto r = next(93);
    CHECK(!r.event.c && r.event.b == -ERROR_WINHTTP_TIMEOUT && r.bytes.empty());
    idle(93);
}

static void cancellation() {
    for (uint32_t stage = 0; stage <= 3; ++stage) {
        Server server;
        CHECK(server.open() && server.start(71, "/api/pull", headers, "{}"));
        server.request("{}");
        if (stage) {
            server.reply("200 OK", std::string(32000, 'a') + "\n{\"status\":\"success\"}");
            CHECK(pending(5000));
        }
        if (stage == 2) { CHECK(next(71).event.c == 1); }
        if (stage == 3) {
            live = false;
            pump();
            live = true;
        } else {
            nw_http_cancel(71);
        }
        idle(71);
        while (pending(10)) pump();
        CHECK(replies.empty());
    }
}

static void invalid(std::mt19937 &rng) {
    Server server;
    CHECK(server.open());
    CHECK(!server.start(0, "/v1/models", headers, "") && !server.start(81, "/v1/models", headers, "", 0));
    for (int i = 0; i < 3000; ++i) {
        std::string text(rng() % 4096 + 1, '\0');
        for (auto &ch : text) ch = (char)rng();
        text[rng() % text.size()] = '\0';
        CHECK(!server.start(81, text, headers, ""));
        CHECK(!server.start(81, "/v1/models", text, ""));
    }
    CHECK(!server.connected(10));
}

int main(int argc, char **argv) {
    WSADATA data{};
    CHECK(!WSAStartup(MAKEWORD(2, 2), &data));
    hidden = CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 1, 1, HWND_MESSAGE, nullptr, GetModuleHandleW(nullptr), nullptr);
    CHECK(hidden);
    std::mt19937 rng(argc > 1 ? (unsigned)strtoul(argv[1], nullptr, 10) : 1);
    invalid(rng);
    for (uint32_t id = 1; id <= 24; ++id) positive(rng, id, id == 24);
    errors();
    cancellation();
    {
        Server a, b;
        CHECK(a.open() && b.open() && a.start(91, "/a", headers, "") && b.start(92, "/b", headers, ""));
        a.request("");
        b.request("");
        nw_http_cancel(0);
        idle(91);
        idle(92);
        CHECK(!a.start(91, "/c", headers, "") && !pending(20));
    }
    DestroyWindow(hidden);
    WSACleanup();
    puts("WinHTTP via loopback, råa byte, flödeskontroll, fel, avbrott och 3 000 slumpfall godkända.");
    return 0;
}
