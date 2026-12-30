// Small ABI bridge for the AMD Ryzen Master Monitoring SDK 3.1 C++ interfaces.
// A single sensor worker owns this state and polls at most once a second.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <string>
#include <ICPUEx.h>
#include <IPlatform.h>
#include <IDeviceManager.h>

namespace {
HMODULE module = nullptr;
IPlatform *platform = nullptr;
ICPUEx *cpu = nullptr;
}

extern "C" void ryzen_close() noexcept {
    cpu = nullptr;
    if (platform) {
        platform->UnInit();
        platform = nullptr;
    }
    if (module) {
        FreeLibrary(module);
        module = nullptr;
    }
}

extern "C" int ryzen_open() noexcept {
    wchar_t path[1024]{};
    DWORD bytes = sizeof(path);
    if (RegGetValueW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\AMD\\RyzenMasterMonitoringSDK",
                     L"InstallationPath", RRF_RT_REG_SZ, nullptr, path, &bytes) != ERROR_SUCCESS)
        return 1;
    if (!path[0] || path[1] != L':' || path[2] != L'\\') return 1;
    std::wstring file(path);
    if (file.back() != L'\\') file += L'\\';
    file += L"bin";
    // The SDK resolves its device provider separately during Init.
    // Run from the registered SDK directory, as in AMD's example.
    if (!SetCurrentDirectoryW(file.c_str())) return 2;
    file += L"\\Platform.dll";
    module = LoadLibraryExW(file.c_str(), nullptr,
                            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!module) return 2;
    using Factory = IPlatform &(__stdcall *)();
    auto factory = reinterpret_cast<Factory>(GetProcAddress(module, "GetPlatform"));
    if (!factory) return 3;
    auto &sdk = factory();
    if (!sdk.Init(nullptr, true)) return 4;
    platform = &sdk;
    cpu = static_cast<ICPUEx *>(sdk.GetIDeviceManager().GetDevice(dtCPU, 0));
    return cpu ? 0 : 5;
}

extern "C" double ryzen_temperature() noexcept {
    CPUParameters data{};
    if (!cpu || cpu->GetCPUParameters(data) != 0) return 0;
    return data.dTemperature;
}
