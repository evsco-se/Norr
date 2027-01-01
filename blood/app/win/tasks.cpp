// Explorer properties, shell links and the task collection. Blood chooses the
// application ID, translated commands, shortcut names and registration policy.
#include "shim.h"
#include <shellapi.h>
#include <propsys.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <objectarray.h>
#include <initguid.h>
#include <propkey.h>

namespace {
constexpr int PATH_ROOM = 32768;
constexpr DWORD MAX_LINK = 1024 * 1024;

bool task_text(const uint8_t *input, size_t len, std::wstring &out, int limit = PATH_ROOM - 1) {
    if (!input || !len || len > 4ull * limit || memchr(input, 0, len)) return false;
    int units = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)input, (int)len, nullptr, 0);
    if (!units || units > limit) return false;
    out.resize(units);
    return MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)input, (int)len, out.data(), units) == units;
}

int64_t task_path(const std::wstring &path, uint8_t *out, size_t room) {
    if (path.empty() || path.size() >= PATH_ROOM) return -1;
    int n = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, path.data(), (int)path.size(), nullptr, 0, nullptr, nullptr);
    if (n <= 0) return -1;
    if (out && (size_t)n <= room && WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, path.data(), (int)path.size(), (char *)out, n, nullptr, nullptr) != n) return -1;
    return n;
}

std::wstring program() {
    std::wstring path(PATH_ROOM, 0);
    DWORD n = GetModuleFileNameW(nullptr, path.data(), PATH_ROOM);
    if (!n || n >= PATH_ROOM) return {};
    path.resize(n);
    return path;
}

std::wstring parent_of(const std::wstring &file) {
    auto at = file.find_last_of(L"\\/");
    if (at == std::wstring::npos) return {};
    return file.substr(0, at == 2 && file[1] == L':' ? 3 : at);
}

HRESULT set_property(IPropertyStore *store, REFPROPERTYKEY key, const std::wstring &text) {
    PROPVARIANT value{};
    value.vt = VT_LPWSTR;
    value.pwszVal = const_cast<wchar_t *>(text.c_str()); // SetValue takes a copy.
    return store->SetValue(key, value);
}

// Explorer reads the other values when the AppID changes.
const PROPERTYKEY *const window_keys[] = {
    &PKEY_AppUserModel_RelaunchCommand, &PKEY_AppUserModel_RelaunchDisplayNameResource,
    &PKEY_AppUserModel_RelaunchIconResource, &PKEY_AppUserModel_ID
};

struct TaskState {
    std::wstring id, exe, inspected;
    std::vector<uint8_t> before;
    ComPtr<IObjectCollection> tasks;
};

// A short-lived STA on a worker. No shell link or collection crosses a thread.
thread_local TaskState *task_state;

HRESULT make_task_link(const std::wstring &exe, const std::wstring &id, const wchar_t *title, const wchar_t *argument, ComPtr<IShellLinkW> &link) {
    HRESULT hr = CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link));
    if (FAILED(hr)) return hr;
    ComPtr<IPropertyStore> store;
    if (FAILED(hr = link->SetPath(exe.c_str())) || FAILED(hr = link->SetIconLocation(exe.c_str(), 0)) ||
        FAILED(hr = link->SetWorkingDirectory(parent_of(exe).c_str())) || FAILED(hr = link.As(&store)) ||
        FAILED(hr = set_property(store.Get(), PKEY_AppUserModel_ID, id))) return hr;
    if (title && (FAILED(hr = link->SetArguments(argument)) || FAILED(hr = set_property(store.Get(), PKEY_Title, title)))) return hr;
    return store->Commit();
}

// Read exactly one bounded ordinary file without following a reparse point.
// Zero is vacant, a negative result means the file must be left alone.
int read_shortcut(const std::wstring &path, std::vector<uint8_t> &bytes, bool updating) {
    HANDLE file = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
    if (file == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? 0 : -1;
    BY_HANDLE_FILE_INFORMATION info{};
    DWORD forbidden = FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT | (updating ? FILE_ATTRIBUTE_READONLY : 0);
    int status = -1;
    if (GetFileType(file) == FILE_TYPE_DISK && GetFileInformationByHandle(file, &info) &&
        !(info.dwFileAttributes & forbidden) && !info.nFileSizeHigh && info.nFileSizeLow && info.nFileSizeLow <= MAX_LINK) {
        bytes.resize(info.nFileSizeLow);
        DWORD got = 0;
        if (ReadFile(file, bytes.data(), info.nFileSizeLow, &got, nullptr) && got == info.nFileSizeLow) status = 1;
    }
    CloseHandle(file);
    return status;
}

// Interpret the bytes just read, so a replacement at this path cannot change
// which link is being inspected. Do not follow the link or resolve its target.
bool shortcut_path(const std::vector<uint8_t> &bytes, const std::wstring &id, std::wstring &target) {
    ComPtr<IShellLinkW> link;
    ComPtr<IPersistStream> persist;
    ComPtr<IStream> stream;
    ComPtr<IPropertyStore> store;
    ComPtr<IShellLinkDataList> data;
    if (FAILED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link))) ||
        FAILED(link.As(&persist)) || FAILED(CreateStreamOnHGlobal(nullptr, TRUE, &stream)) ||
        FAILED(stream->Write(bytes.data(), (ULONG)bytes.size(), nullptr)) || FAILED(stream->Seek({}, STREAM_SEEK_SET, nullptr)) ||
        FAILED(persist->Load(stream.Get())) || FAILED(link.As(&store)) || FAILED(link.As(&data))) return false;
    PROPVARIANT app{};
    bool matches = SUCCEEDED(store->GetValue(PKEY_AppUserModel_ID, &app)) && app.vt == VT_LPWSTR && app.pwszVal && id == app.pwszVal;
    PropVariantClear(&app);
    WORD hotkey = 0;
    int show = 0, index = -1;
    DWORD flags = 0;
    if (!matches || FAILED(link->GetHotkey(&hotkey)) || hotkey || FAILED(link->GetShowCmd(&show)) ||
        show != SW_SHOWNORMAL || FAILED(data->GetFlags(&flags)) || (flags & SLDF_RUNAS_USER)) return false;
    std::vector<wchar_t> text(PATH_ROOM);
    if (FAILED(link->GetArguments(text.data(), PATH_ROOM)) || text.front() ||
        FAILED(link->GetDescription(text.data(), PATH_ROOM)) || text.front() ||
        FAILED(link->GetPath(text.data(), PATH_ROOM, nullptr, SLGP_RAWPATH)) || !text.front() || text.back()) return false;
    target = text.data();
    return SUCCEEDED(link->GetWorkingDirectory(text.data(), PATH_ROOM)) && !text.back() && parent_of(target) == text.data() &&
           SUCCEEDED(link->GetIconLocation(text.data(), PATH_ROOM, &index)) && !text.back() && !index && target == text.data();
}
} // namespace

extern "C" bool nw_task_identify(const uint8_t *app, size_t len) {
    std::wstring id;
    return task_text(app, len, id, 128) && SUCCEEDED(SetCurrentProcessExplicitAppUserModelID(id.c_str()));
}

extern "C" void nw_task_clear() {
    ComPtr<IPropertyStore> store;
    if (!frame_hwnd() || FAILED(SHGetPropertyStoreForWindow(frame_hwnd(), IID_PPV_ARGS(&store)))) return;
    PROPVARIANT empty{};
    for (size_t i = ARRAYSIZE(window_keys); i; --i) store->SetValue(*window_keys[i - 1], empty);
}

extern "C" bool nw_task_window(const uint8_t *app, size_t len, const uint8_t *name, size_t size) {
    std::wstring id, label, exe = program();
    ComPtr<IPropertyStore> store;
    if (!frame_hwnd() || exe.empty() || !task_text(app, len, id, 128) || !task_text(name, size, label, 1024) ||
        FAILED(SHGetPropertyStoreForWindow(frame_hwnd(), IID_PPV_ARGS(&store)))) return false;
    std::wstring values[] = {L"\"" + exe + L"\"", label, exe + L",-1", id};
    for (size_t i = 0; i < ARRAYSIZE(window_keys); ++i) {
        if (FAILED(set_property(store.Get(), *window_keys[i], values[i]))) {
            nw_task_clear();
            return false;
        }
    }
    return true;
}

extern "C" void nw_task_end() {
    if (!task_state) return;
    auto *state = task_state;
    task_state = nullptr;
    delete state;
    CoUninitialize();
}

extern "C" bool nw_task_begin(const uint8_t *app, size_t len) {
    std::wstring id;
    if (task_state || !task_text(app, len, id, 128) || FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED))) return false;
    task_state = new TaskState{};
    task_state->id = std::move(id);
    task_state->exe = program();
    if (task_state->exe.empty() ||
        FAILED(CoCreateInstance(CLSID_EnumerableObjectCollection, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&task_state->tasks)))) {
        nw_task_end();
        return false;
    }
    return true;
}

extern "C" bool nw_task_add(const uint8_t *text, size_t len, const uint8_t *arg, size_t size) {
    std::wstring title, argument;
    if (!task_state || !task_text(text, len, title, 1024) || !task_text(arg, size, argument, 1024)) return false;
    ComPtr<IShellLinkW> link;
    return SUCCEEDED(make_task_link(task_state->exe, task_state->id, title.c_str(), argument.c_str(), link)) &&
           SUCCEEDED(task_state->tasks->AddObject(link.Get()));
}

extern "C" bool nw_task_commit() {
    ComPtr<ICustomDestinationList> list;
    ComPtr<IObjectArray> removed;
    UINT slots = 0;
    if (!task_state || FAILED(CoCreateInstance(CLSID_DestinationList, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&list))) ||
        FAILED(list->SetAppID(task_state->id.c_str())) || FAILED(list->BeginList(&slots, IID_PPV_ARGS(&removed)))) return false;
    if (SUCCEEDED(list->AddUserTasks(task_state->tasks.Get())) && SUCCEEDED(list->CommitList())) return true;
    list->AbortList();
    return false;
}

extern "C" uint64_t nw_task_dir(uint8_t *out, size_t room) {
    PWSTR folder = nullptr;
    if (!task_state || FAILED(SHGetKnownFolderPath(FOLDERID_Programs, KF_FLAG_DEFAULT, nullptr, &folder))) return 0;
    int64_t n = task_path(folder, out, room);
    CoTaskMemFree(folder);
    return n > 0 ? (uint64_t)n : 0;
}

extern "C" int64_t nw_task_target(const uint8_t *file, size_t len, const uint8_t *app, size_t size, uint8_t *out, size_t room) {
    if (!task_state) return -1;
    task_state->inspected.clear();
    task_state->before.clear();
    std::wstring path, id, target;
    if (!task_text(file, len, path) || !task_text(app, size, id, 128) || id != task_state->id) return -1;
    int state = read_shortcut(path, task_state->before, false);
    if (state <= 0) return state;
    if (!shortcut_path(task_state->before, id, target)) return -1;
    int64_t bytes = task_path(target, out, room);
    if (bytes > 0) task_state->inspected = std::move(path);
    return bytes;
}

// No-replace move for a vacant name. For an upgrade, check the exact snapshot
// again after COM has pumped messages and finished saving the new shortcut.
extern "C" int32_t nw_task_save(const uint8_t *file, size_t len, bool replace) {
    std::wstring path;
    if (!task_state || !task_text(file, len, path) || !path.ends_with(L".lnk") || parent_of(path).empty()) return -1;
    if (replace && path != task_state->inspected) return 0;
    GUID token;
    wchar_t unique[48];
    ComPtr<IShellLinkW> link;
    ComPtr<IPersistFile> persist;
    if (FAILED(CoCreateGuid(&token)) || !StringFromGUID2(token, unique, ARRAYSIZE(unique)) ||
        FAILED(make_task_link(task_state->exe, task_state->id, nullptr, nullptr, link)) || FAILED(link.As(&persist))) return -1;
    std::wstring temp = parent_of(path) + L"\\." + unique + L".lnk";
    if (GetFileAttributesW(temp.c_str()) != INVALID_FILE_ATTRIBUTES || GetLastError() != ERROR_FILE_NOT_FOUND) return -1;
    int32_t result = -1;
    if (SUCCEEDED(persist->Save(temp.c_str(), FALSE))) {
        if (replace) {
            std::vector<uint8_t> now;
            if (read_shortcut(path, now, true) != 1 || now != task_state->before) result = 0;
            else if (MoveFileExW(temp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING)) result = 1;
        } else if (MoveFileW(temp.c_str(), path.c_str())) result = 1;
        else if (GetFileAttributesW(path.c_str()) != INVALID_FILE_ATTRIBUTES) result = 0;
    }
    if (result == 1) SHChangeNotify(replace ? SHCNE_UPDATEITEM : SHCNE_CREATE, SHCNF_PATHW, path.c_str(), nullptr);
    else DeleteFileW(temp.c_str());
    return result;
}
