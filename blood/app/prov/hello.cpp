// Anropar aldrig verifieraren. Vi provar felvägar, indata, livslängden på nekade
// svar, Windows slumptal och nollställning. Bara testprogrammet har denna kö.
#include "../win/hello.cpp"
#include <cstdio>
#include <random>

static std::vector<std::function<void()>> queue;
static std::vector<Event> received;
static HWND hidden;
static uint32_t live;

void on_loop(std::function<void()> work) { queue.push_back(std::move(work)); }
uint32_t frame_id() { return 0; }
HWND frame_hwnd() { return nullptr; } // ingen ägare som kan visa en fråga
HWND frame_for(uint32_t id) { return id && id == live ? hidden : nullptr; }
int64_t ask(Event event, std::string, std::string, int64_t otherwise) {
    received.push_back(event);
    return otherwise;
}
static void drain() {
    for (auto &work : queue) work();
    queue.clear();
}

#define CHECK(x) do { if (!(x)) { printf("Fel på rad %d: %s\n", __LINE__, #x); return 1; } } while (0)

int main(int argc, char **argv) {
    std::mt19937_64 random(argc > 1 ? strtoull(argv[1], nullptr, 10) : 1);
    const auto *text = (const uint8_t *)"Verifiera";
    // Inget av dessa anrop har något ägarfönster.
    CHECK(!nw_hello(0, text, 9));
    CHECK(!nw_hello(UINT64_MAX, text, 9));
    CHECK(!nw_hello(1, text, 9));
    CHECK(!nw_hello(1, nullptr, 0));
    CHECK(!nw_hello(1, text, SIZE_MAX));
    CHECK(received.empty() && queue.empty());
    std::wstring prompt;
    CHECK(hello_prompt(text, 9, prompt) && prompt == L"Verifiera");
    CHECK(!hello_prompt(nullptr, 9, prompt) && !hello_prompt(text, 0, prompt));
    CHECK(!hello_prompt((const uint8_t *)"abo\0z", 5, prompt));
    CHECK(!hello_prompt((const uint8_t *)"\xed\xa0\x80", 3, prompt));
    CHECK(!hello_prompt((const uint8_t *)"\xf0\x9f", 2, prompt));
    CHECK(!nw_random(nullptr, 0) && !nw_random(nullptr, 24));
    nw_wipe(nullptr, 0);

    // Gå igenom samtliga kända avslag och några okända resultat. Funktionen
    // nedan jämför enbart enumvärden. Den skapar ingen verifiering eller händelse.
    using namespace ABI::Windows::Security::Credentials::UI;
    CHECK(hello_verified(S_OK, UserConsentVerificationResult_Verified));
    CHECK(!hello_verified(S_FALSE, UserConsentVerificationResult_Verified));
    CHECK(!hello_verified(E_ABORT, UserConsentVerificationResult_Verified));
    for (int n = 1; n <= 16; ++n)
        CHECK(!hello_verified(S_OK, (UserConsentVerificationResult)n));

    for (unsigned round = 0; round < 5000; ++round) {
        size_t len = random() % 4200;
        std::vector<uint8_t> v(len + 2, 0xa5);
        auto part = v.data() + 1;
        CHECK(nw_random(part, len) == (len != 0));
        CHECK(v.front() == 0xa5 && v.back() == 0xa5);
        std::vector<uint8_t> second(24);
        CHECK(nw_random(second.data(), second.size()));
        if (len >= 24) CHECK(memcmp(part, second.data(), second.size()));
        if (round % 3 == 0) {
            for (size_t j = 0; j < len; ++j) part[j] = (uint8_t)('a' + random() % 26);
            CHECK(hello_prompt(part, len, prompt) == (len != 0 && len <= 4096));
        } else if (hello_prompt(part, len, prompt)) {
            CHECK(len && len <= 4096 && !memchr(part, 0, len));
            CHECK(MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)part, (int)len, nullptr, 0) == (int)prompt.size());
        }
        nw_wipe(part, len);
        nw_wipe(second.data(), second.size());
        CHECK(v.front() == 0xa5 && v.back() == 0xa5);
        CHECK(std::all_of(part, part + len, [](uint8_t b) { return !b; }));
        CHECK(std::all_of(second.begin(), second.end(), [](uint8_t b) { return !b; }));
    }

    // Enbart nekade svar går genom provkön. Försök ge dem till stängda,
    // återanvända och felaktiga fönster. Bara ett av svaren ska komma fram.
    hidden = CreateWindowExW(0, L"STATIC", L"", WS_OVERLAPPEDWINDOW, 0, 0, 1, 1, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    CHECK(hidden);
    live = 12;
    auto first = std::make_shared<HelloRequest>(hidden, live, 1);
    CHECK(keep_request(first));
    finish_hello(first, false);
    nw_hello_cancel(live);
    CHECK(first->canceled());
    drain();
    CHECK(received.empty());
    auto old = std::make_shared<HelloRequest>(hidden, live, 2);
    CHECK(keep_request(old));
    finish_hello(old, false);
    ++live;
    drain();
    CHECK(received.empty());
    auto current = std::make_shared<HelloRequest>(hidden, live, INT64_MAX);
    CHECK(keep_request(current));
    nw_hello_cancel(live - 1);
    CHECK(!current->canceled());
    finish_hello(current, false);
    finish_hello(current, false);
    drain();
    CHECK(received.size() == 1 && received[0].kind == 62 && received[0].frame == live && received[0].a == INT64_MAX && !received[0].b);
    auto last = std::make_shared<HelloRequest>(hidden, live, 3);
    CHECK(keep_request(last));
    nw_hello_cancel(0);
    finish_hello(last, false);
    CHECK(last->canceled() && !keep_request(last));
    drain();
    CHECK(received.size() == 1);
    DestroyWindow(hidden);
    puts("5 000 slumpfall, nollställning och nekade svar godkända. Ingen Windows Hello-fråga visades.");
    return 0;
}
