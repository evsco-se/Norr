// Riktiga COM-objekt, en unik tillfällig AppID och bara egna provfiler.
// Läs också tillbaka alla egenskaper på uppgifterna innan listan publiceras.
#include "../win/tasks.cpp"
#include <cstdio>
#include <random>

static HWND hidden;
HWND frame_hwnd() { return hidden; } // provets riktiga men dolda Win32-fönster

#define CHECK(x) do { if (!(x)) { printf("Fel på rad %d: %s\n", __LINE__, #x); return false; } } while (0)
#define BYTES(s) (const uint8_t *)(s).data(), (s).size()

static bool property(IPropertyStore *store, REFPROPERTYKEY key, const std::wstring &value) {
    PROPVARIANT v{};
    bool ok = SUCCEEDED(store->GetValue(key, &v)) && (value.empty() ? v.vt == VT_EMPTY : v.vt == VT_LPWSTR && v.pwszVal && v.pwszVal == value);
    PropVariantClear(&v);
    return ok;
}

static std::string utf8(const std::wstring &s) {
    int len = WideCharToMultiByte(CP_UTF8, 0, s.c_str(), -1, nullptr, 0, nullptr, nullptr);
    std::string buf(len, 0);
    WideCharToMultiByte(CP_UTF8, 0, s.c_str(), -1, buf.data(), len, nullptr, nullptr);
    buf.pop_back();
    return buf;
}

static bool write_bytes(const std::wstring &path, const std::string &data) {
    HANDLE h = CreateFileW(path.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return false;
    DWORD wrote;
    bool ok = WriteFile(h, data.data(), (DWORD)data.size(), &wrote, nullptr) && wrote == data.size();
    CloseHandle(h);
    return ok;
}

static bool test_window(const std::wstring &id, const std::wstring &exe) {
    const std::string app = utf8(id), name = "Norr-Blood";
    CHECK(nw_task_identify(BYTES(app)));
    PWSTR actual{};
    CHECK(SUCCEEDED(GetCurrentProcessExplicitAppUserModelID(&actual)));
    bool same = actual && actual == id;
    CoTaskMemFree(actual);
    CHECK(same);
    CHECK(nw_task_window(BYTES(app), BYTES(name)));
    ComPtr<IPropertyStore> store;
    CHECK(SUCCEEDED(SHGetPropertyStoreForWindow(hidden, IID_PPV_ARGS(&store))));
    CHECK(property(store.Get(), PKEY_AppUserModel_RelaunchCommand, L"\"" + exe + L"\""));
    CHECK(property(store.Get(), PKEY_AppUserModel_RelaunchDisplayNameResource, L"Norr-Blood"));
    CHECK(property(store.Get(), PKEY_AppUserModel_RelaunchIconResource, exe + L",-1"));
    CHECK(property(store.Get(), PKEY_AppUserModel_ID, id));
    nw_task_clear();
    CHECK(property(store.Get(), PKEY_AppUserModel_ID, L""));
    CHECK(property(store.Get(), PKEY_AppUserModel_RelaunchCommand, L""));
    CHECK(property(store.Get(), PKEY_AppUserModel_RelaunchDisplayNameResource, L""));
    CHECK(property(store.Get(), PKEY_AppUserModel_RelaunchIconResource, L""));
    return true;
}

static bool test_tasks(const std::wstring &id, const std::wstring &exe) {
    const wchar_t *names[] = {L"Nytt fönster", L"Nytt inkognitofönster", L"Bokmärken", L"Historik", L"Inställningar"};
    const wchar_t *args[] = {L"--new-window", L"--incognito", L"--bookmarks", L"--history", L"--settings"};
    const std::wstring dir = exe.substr(0, exe.rfind(L'\\'));
    std::vector<wchar_t> text(32768);
    for (UINT i = 0; i < ARRAYSIZE(args); ++i) {
        auto name = utf8(names[i]), arg = utf8(args[i]);
        CHECK(nw_task_add(BYTES(name), BYTES(arg)));
    }
    UINT count = 0;
    CHECK(SUCCEEDED(task_state->tasks->GetCount(&count)) && count == ARRAYSIZE(args));
    for (UINT i = 0; i < count; ++i) {
        ComPtr<IShellLinkW> link;
        ComPtr<IPropertyStore> store;
        CHECK(SUCCEEDED(task_state->tasks->GetAt(i, IID_PPV_ARGS(&link))));
        CHECK(SUCCEEDED(link.As(&store)));
        CHECK(property(store.Get(), PKEY_AppUserModel_ID, id));
        CHECK(property(store.Get(), PKEY_Title, names[i]));
        CHECK(SUCCEEDED(link->GetPath(text.data(), (int)text.size(), nullptr, SLGP_RAWPATH)) && text.data() == exe);
        CHECK(SUCCEEDED(link->GetWorkingDirectory(text.data(), (int)text.size())) && text.data() == dir);
        CHECK(SUCCEEDED(link->GetArguments(text.data(), (int)text.size())) && !wcscmp(text.data(), args[i]));
        int icon = -1;
        CHECK(SUCCEEDED(link->GetIconLocation(text.data(), (int)text.size(), &icon)) && !icon && text.data() == exe);
    }
    return true;
}

static bool test_links(const std::wstring &id, const std::wstring &exe, unsigned seed) {
    const auto dir = exe.substr(0, exe.rfind(L'\\')), previous = dir + L"\\old";
    CHECK(CreateDirectoryW(previous.c_str(), nullptr));
    const auto old = previous + L"\\Norr-Blood.exe", path = dir + L"\\Norr-Blood.lnk", other = dir + L"\\Norr-Blood webbläsare.lnk";
    CHECK(write_bytes(old, "old"));
    const std::string file = utf8(path), fallback = utf8(other), app = utf8(id), expected = utf8(exe);
    std::vector<uint8_t> text(128 * 1024);
    auto inspect = [&](const std::string &p) { return nw_task_target(BYTES(p), BYTES(app), text.data(), text.size()); };
    CHECK(inspect(file) == 0 && !nw_task_save(BYTES(file), true));
    CHECK(nw_task_save(BYTES(file), false) == 1);
    CHECK(inspect(file) == (int64_t)expected.size() && !memcmp(text.data(), expected.data(), expected.size()));
    CHECK(nw_task_save(BYTES(file), false) == 0);
    CHECK(DeleteFileW(path.c_str()) && inspect(file) == 0);
    for (int variation = 0; variation <= 9; ++variation) {
        ComPtr<IShellLinkW> link;
        ComPtr<IPersistFile> save;
        CHECK(SUCCEEDED(make_task_link(old, variation == 1 ? id + L"X" : id, nullptr, nullptr, link)));
        CHECK(SUCCEEDED(link.As(&save)));
        if (variation == 2) CHECK(SUCCEEDED(link->SetArguments(L"--incognito")));
        if (variation == 3) CHECK(SUCCEEDED(link->SetDescription(L"egen")));
        if (variation == 4) CHECK(SUCCEEDED(link->SetHotkey('A')));
        if (variation == 5) CHECK(SUCCEEDED(link->SetShowCmd(SW_SHOWMAXIMIZED)));
        if (variation == 6) CHECK(SUCCEEDED(link->SetIconLocation(old.c_str(), 2)));
        if (variation == 7) CHECK(SUCCEEDED(link->SetIconLocation(exe.c_str(), 0)));
        if (variation == 8) CHECK(SUCCEEDED(link->SetWorkingDirectory(dir.c_str())));
        if (variation == 9) {
            ComPtr<IShellLinkDataList> data;
            DWORD flags;
            CHECK(SUCCEEDED(link.As(&data)) && SUCCEEDED(data->GetFlags(&flags)));
            CHECK(SUCCEEDED(data->SetFlags(flags | SLDF_RUNAS_USER)));
        }
        CHECK(SUCCEEDED(save->Save(path.c_str(), FALSE)));
        if (variation) {
            CHECK(inspect(file) == -1 && nw_task_save(BYTES(file), true) == 0);
            continue;
        }
        CHECK(inspect(file) == (int64_t)utf8(old).size() && !memcmp(text.data(), utf8(old).data(), utf8(old).size()));
        CHECK(SetFileAttributesW(path.c_str(), FILE_ATTRIBUTE_READONLY));
        CHECK(nw_task_save(BYTES(file), true) == 0);
        CHECK(SetFileAttributesW(path.c_str(), FILE_ATTRIBUTE_NORMAL));
        CHECK(inspect(file) > 0 && write_bytes(path, "changed"));
        CHECK(nw_task_save(BYTES(file), true) == 0 && inspect(file) < 0);
        CHECK(SUCCEEDED(save->Save(path.c_str(), FALSE)) && inspect(file) > 0);
        CHECK(nw_task_save(BYTES(file), true) == 1 && inspect(file) == (int64_t)expected.size());
    }
    CHECK(inspect(fallback) == 0 && nw_task_save(BYTES(fallback), false) == 1);
    CHECK(inspect(fallback) == (int64_t)expected.size());
    std::vector<uint8_t> good;
    CHECK(read_shortcut(other, good, false) == 1 && good.size() > 80);
    // Explorer kan fortfarande läsa den genväg som precis anmäldes till skalet.
    // Ge slumpprovet en egen fil som aldrig publiceras.
    const auto sample = dir + L"\\sample.tmp";
    const auto sample_path = utf8(sample);
    CHECK(write_bytes(sample, std::string(1024 * 1024 + 1, 'a')) && inspect(sample_path) < 0);
    std::mt19937 rng(seed);
    for (unsigned i = 0; i < 500; ++i) {
        std::string bytes(rng() % 4096, 0);
        for (auto &ch : bytes) ch = (char)rng();
        if (i % 2) {
            std::string cut((const char *)good.data(), rng() % good.size());
            CHECK(write_bytes(sample, cut));
            auto n = inspect(sample_path);
            CHECK(n == -1 || (n == (int64_t)expected.size() && !memcmp(text.data(), expected.data(), expected.size())));
        } else {
            CHECK(write_bytes(sample, bytes));
            CHECK(inspect(sample_path) == -1);
        }
        bytes.insert(bytes.begin(), i % 2 ? '\0' : '\xff');
        CHECK(nw_task_target(BYTES(bytes), BYTES(app), text.data(), rng() % 32) < 0);
        CHECK(!nw_task_add(BYTES(bytes), BYTES(app)));
        CHECK(!nw_task_add(BYTES(app), BYTES(bytes)));
    }
    return true;
}

int wmain(int argc, wchar_t **argv) {
    if (argc != 2 || FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED))) return 1;
    GUID token;
    wchar_t unique[48], path[32768];
    if (FAILED(CoCreateGuid(&token)) || !StringFromGUID2(token, unique, ARRAYSIZE(unique)) || !GetModuleFileNameW(nullptr, path, ARRAYSIZE(path))) return 1;
    wchar_t temporary[32768], profile[32768];
    if (!GetEnvironmentVariableW(L"TEMP", temporary, ARRAYSIZE(temporary)) ||
        !GetEnvironmentVariableW(L"NORR_PROFILE", profile, ARRAYSIZE(profile)) ||
        path != std::wstring(temporary) + L"\\Norr-Blood.exe" || profile != std::wstring(temporary) + L"\\provprofil") return 1;
    const auto id = std::wstring(L"Norr.Blood.Test.") + unique;
    const auto app = utf8(id);
    hidden = CreateWindowExW(0, L"STATIC", L"", WS_OVERLAPPEDWINDOW, 0, 0, 1, 1, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    bool ok = hidden && test_window(id, path) && nw_task_begin(BYTES(app));
    if (ok) {
        ok = !nw_task_begin(BYTES(app)) && test_tasks(id, path) && test_links(id, path, (unsigned)wcstoul(argv[1], nullptr, 10));
        if (ok && !nw_task_commit()) {
            puts("Kunde inte publicera provlistan.");
            ok = false;
        }
        nw_task_end();
        ComPtr<ICustomDestinationList> cleanup;
        if (FAILED(CoCreateInstance(CLSID_DestinationList, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&cleanup))) ||
            FAILED(cleanup->DeleteList(id.c_str()))) ok = false;
    }
    if (hidden) DestroyWindow(hidden);
    CoUninitialize();
    if (ok) puts("Fönstret, fem kommandon, genvägar, 500 slumpfall och unik COM-lista godkända.");
    return ok ? 0 : 1;
}
