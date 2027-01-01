// Only ProvCast.ps1 links this file. Deny every request except the three
// Lounge POSTs and route them to the test process without resolving a name.
#define nw_http cast_local_http
#include "../win/http.cpp"
#undef nw_http

extern "C" unsigned cast_local_lounge() { return 11; }

extern "C" bool nw_http(uint32_t id, const uint8_t *host, size_t host_len, uint32_t port,
                        const uint8_t *path, size_t path_len, bool secure, const uint8_t *headers, size_t header_len,
                        const uint8_t *body, size_t len, uint32_t timeout_ms) {
    static constexpr char expected[] = "www.youtube.com";
    static constexpr char prefix[] = "/api/lounge/";
    static constexpr uint8_t local[] = "127.0.0.1";
    if (!secure || port != 443 || !host || host_len != sizeof expected - 1 || memcmp(host, expected, host_len) ||
        !path || path_len < sizeof prefix - 1 || memcmp(path, prefix, sizeof prefix - 1) || !body || !len) return false;
    return cast_local_http(id, local, sizeof local - 1, 8010, path, path_len, false,
                           headers, header_len, body, len, timeout_ms);
}
