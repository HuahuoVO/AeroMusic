use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/icon.png");
    println!("cargo:rerun-if-changed=tauri.conf.json");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "gnu" {
        embed_webview2_loader_for_gnu();
    }

    tauri_build::build()
}

fn find_webview2_dll(out_dir: &Path, arch_dir: &str) -> Option<PathBuf> {
    // 1. 从 target/<profile>/build/ 向上查找 Cargo 已构建的 webview2-com-sys 输出目录
    for ancestor in out_dir.ancestors().take(6) {
        let build_dir = ancestor.join("build");
        if build_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&build_dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name == "webview2-com-sys" || name.starts_with("webview2-com-sys-") {
                        // 兼容 Cargo 新旧 build 目录布局
                        let direct = entry.path().join("out").join(arch_dir).join("WebView2Loader.dll");
                        if direct.is_file() {
                            return Some(direct);
                        }
                        if let Ok(sub) = fs::read_dir(entry.path()) {
                            for s in sub.flatten() {
                                let nested = s.path().join("out").join(arch_dir).join("WebView2Loader.dll");
                                if nested.is_file() {
                                    return Some(nested);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. 兜底从 CARGO_HOME/registry/src 查找 webview2-com-sys 包内原文件
    if let Ok(cargo_home) = env::var("CARGO_HOME") {
        let reg_src = PathBuf::from(cargo_home).join("registry").join("src");
        if let Ok(registries) = fs::read_dir(reg_src) {
            for reg in registries.flatten() {
                if let Ok(crates) = fs::read_dir(reg.path()) {
                    for c in crates.flatten() {
                        if c.file_name().to_string_lossy().starts_with("webview2-com-sys-") {
                            let cand = c.path().join(arch_dir).join("WebView2Loader.dll");
                            if cand.is_file() {
                                return Some(cand);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

fn embed_webview2_loader_for_gnu() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".to_string());
    let arch_dir = match target_arch.as_str() {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        _ => "x64",
    };

    let dll_path = find_webview2_dll(&out_dir, arch_dir)
        .expect("Failed to locate WebView2Loader.dll from webview2-com-sys for embedding");
    let dll_bytes = fs::read(&dll_path).expect("Failed to read WebView2Loader.dll");
    let dll_len = dll_bytes.len();

    // 生成内嵌字节数组头文件（~157KB）
    let header_path = out_dir.join("webview2_dll_data.h");
    {
        let mut f = fs::File::create(&header_path).expect("create webview2_dll_data.h");
        writeln!(f, "#pragma once").unwrap();
        writeln!(f, "#define AERO_WV2_DLL_SIZE {}u", dll_len).unwrap();
        writeln!(f, "static const unsigned char kAeroWv2Dll[{}] = {{", dll_len).unwrap();
        for chunk in dll_bytes.chunks(20) {
            write!(f, "  ").unwrap();
            for b in chunk {
                write!(f, "0x{:02x},", b).unwrap();
            }
            writeln!(f).unwrap();
        }
        writeln!(f, "}};").unwrap();
    }

    // 生成线程安全的 WebView2Loader 静态内嵌垫片（导出全部 5 个标准符号，消除对外部 DLL 的 PE 导入依赖）
    let c_src_path = out_dir.join("webview2_embed.c");
    let c_code = r#"
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <wchar.h>
#include <stdint.h>
#include "webview2_dll_data.h"

typedef HRESULT (WINAPI *PFN_CompareBrowserVersions)(LPCWSTR, LPCWSTR, int*);
typedef HRESULT (WINAPI *PFN_CreateEnv)(void*);
typedef HRESULT (WINAPI *PFN_CreateEnvWithOpts)(LPCWSTR, LPCWSTR, void*, void*);
typedef HRESULT (WINAPI *PFN_GetVersion)(LPCWSTR, LPWSTR*);
typedef HRESULT (WINAPI *PFN_GetVersionWithOpts)(LPCWSTR, void*, LPWSTR*);

static INIT_ONCE g_wv2_once = INIT_ONCE_STATIC_INIT;
static HMODULE g_wv2_mod = NULL;
static PFN_CompareBrowserVersions g_pfn_cmp = NULL;
static PFN_CreateEnv g_pfn_create = NULL;
static PFN_CreateEnvWithOpts g_pfn_create_opts = NULL;
static PFN_GetVersion g_pfn_getver = NULL;
static PFN_GetVersionWithOpts g_pfn_getver_opts = NULL;

static BOOL write_dll_if_needed(const wchar_t *dir_path, wchar_t *out_dll_path, size_t cap) {
    wchar_t tmp_path[MAX_PATH];
    WIN32_FILE_ATTRIBUTE_DATA fad;
    CreateDirectoryW(dir_path, NULL);
    _snwprintf(out_dll_path, cap, L"%ls\\WebView2Loader_%u.dll", dir_path, (unsigned)AERO_WV2_DLL_SIZE);
    out_dll_path[cap - 1] = L'\0';

    if (GetFileAttributesExW(out_dll_path, GetFileExInfoStandard, &fad) &&
        fad.nFileSizeHigh == 0 && fad.nFileSizeLow == (DWORD)AERO_WV2_DLL_SIZE) {
        return TRUE;
    }

    _snwprintf(tmp_path, MAX_PATH, L"%ls\\WebView2Loader_%u_%lu.tmp",
               dir_path, (unsigned)AERO_WV2_DLL_SIZE, (unsigned long)GetCurrentProcessId());
    tmp_path[MAX_PATH - 1] = L'\0';

    HANDLE h = CreateFileW(tmp_path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        return FALSE;
    }
    DWORD total = 0;
    while (total < (DWORD)AERO_WV2_DLL_SIZE) {
        DWORD written = 0;
        if (!WriteFile(h, kAeroWv2Dll + total, (DWORD)AERO_WV2_DLL_SIZE - total, &written, NULL) || written == 0) {
            CloseHandle(h);
            DeleteFileW(tmp_path);
            return FALSE;
        }
        total += written;
    }
    CloseHandle(h);

    if (!MoveFileExW(tmp_path, out_dll_path, MOVEFILE_REPLACE_EXISTING)) {
        DeleteFileW(tmp_path);
        // 若另一进程刚落盘成功，校验尺寸后同样可用
        if (GetFileAttributesExW(out_dll_path, GetFileExInfoStandard, &fad) &&
            fad.nFileSizeHigh == 0 && fad.nFileSizeLow == (DWORD)AERO_WV2_DLL_SIZE) {
            return TRUE;
        }
        return FALSE;
    }
    return TRUE;
}

static BOOL CALLBACK init_wv2_once_cb(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    (void)once; (void)param; (void)ctx;
    wchar_t base[MAX_PATH];
    wchar_t app_dir[MAX_PATH];
    wchar_t rt_dir[MAX_PATH];
    wchar_t dll_path[MAX_PATH];
    BOOL ok = FALSE;

    // 优先使用已存在的同目录或系统路径中的 WebView2Loader.dll，否则自动释放内嵌副本到 LocalAppData / Temp
    g_wv2_mod = LoadLibraryW(L"WebView2Loader.dll");
    if (!g_wv2_mod) {
        DWORD n = GetEnvironmentVariableW(L"LOCALAPPDATA", base, MAX_PATH);
        if (n > 0 && n < MAX_PATH - 48) {
            _snwprintf(app_dir, MAX_PATH, L"%ls\\AeroMusic", base);
            app_dir[MAX_PATH - 1] = L'\0';
            CreateDirectoryW(app_dir, NULL);
            _snwprintf(rt_dir, MAX_PATH, L"%ls\\runtime", app_dir);
            rt_dir[MAX_PATH - 1] = L'\0';
            ok = write_dll_if_needed(rt_dir, dll_path, MAX_PATH);
        }
        if (!ok) {
            DWORD tn = GetTempPathW(MAX_PATH, base);
            if (tn > 0 && tn < MAX_PATH - 48) {
                _snwprintf(rt_dir, MAX_PATH, L"%lsAeroMusicRuntime", base);
                rt_dir[MAX_PATH - 1] = L'\0';
                ok = write_dll_if_needed(rt_dir, dll_path, MAX_PATH);
            }
        }
        if (ok) {
            g_wv2_mod = LoadLibraryW(dll_path);
        }
    }

    if (g_wv2_mod) {
        g_pfn_cmp = (PFN_CompareBrowserVersions)GetProcAddress(g_wv2_mod, "CompareBrowserVersions");
        g_pfn_create = (PFN_CreateEnv)GetProcAddress(g_wv2_mod, "CreateCoreWebView2Environment");
        g_pfn_create_opts = (PFN_CreateEnvWithOpts)GetProcAddress(g_wv2_mod, "CreateCoreWebView2EnvironmentWithOptions");
        g_pfn_getver = (PFN_GetVersion)GetProcAddress(g_wv2_mod, "GetAvailableCoreWebView2BrowserVersionString");
        g_pfn_getver_opts = (PFN_GetVersionWithOpts)GetProcAddress(g_wv2_mod, "GetAvailableCoreWebView2BrowserVersionStringWithOptions");
    }
    return TRUE;
}

static void ensure_wv2(void) {
    InitOnceExecuteOnce(&g_wv2_once, init_wv2_once_cb, NULL, NULL);
}

HRESULT WINAPI CompareBrowserVersions(LPCWSTR v1, LPCWSTR v2, int *res) {
    ensure_wv2();
    return g_pfn_cmp ? g_pfn_cmp(v1, v2, res) : E_FAIL;
}

HRESULT WINAPI CreateCoreWebView2Environment(void *handler) {
    ensure_wv2();
    return g_pfn_create ? g_pfn_create(handler) : E_FAIL;
}

HRESULT WINAPI CreateCoreWebView2EnvironmentWithOptions(LPCWSTR folder, LPCWSTR user_dir, void *opts, void *handler) {
    ensure_wv2();
    return g_pfn_create_opts ? g_pfn_create_opts(folder, user_dir, opts, handler) : E_FAIL;
}

HRESULT WINAPI GetAvailableCoreWebView2BrowserVersionString(LPCWSTR folder, LPWSTR *ver) {
    ensure_wv2();
    return g_pfn_getver ? g_pfn_getver(folder, ver) : E_FAIL;
}

HRESULT WINAPI GetAvailableCoreWebView2BrowserVersionStringWithOptions(LPCWSTR folder, void *opts, LPWSTR *ver) {
    ensure_wv2();
    return g_pfn_getver_opts ? g_pfn_getver_opts(folder, opts, ver) : E_FAIL;
}

void * const __imp_CompareBrowserVersions = (void *)&CompareBrowserVersions;
void * const __imp_CreateCoreWebView2Environment = (void *)&CreateCoreWebView2Environment;
void * const __imp_CreateCoreWebView2EnvironmentWithOptions = (void *)&CreateCoreWebView2EnvironmentWithOptions;
void * const __imp_GetAvailableCoreWebView2BrowserVersionString = (void *)&GetAvailableCoreWebView2BrowserVersionString;
void * const __imp_GetAvailableCoreWebView2BrowserVersionStringWithOptions = (void *)&GetAvailableCoreWebView2BrowserVersionStringWithOptions;
"#;
    fs::write(&c_src_path, c_code).expect("write webview2_embed.c");

    let obj_path = out_dir.join("webview2_embed.o");
    let lib_path = out_dir.join("libwebview2_embed.a");

    let gcc_status = Command::new("gcc")
        .args(["-O2", "-c"])
        .arg(&c_src_path)
        .arg("-I")
        .arg(&out_dir)
        .arg("-o")
        .arg(&obj_path)
        .status()
        .expect("Failed to invoke gcc for embedded WebView2Loader shim");
    assert!(gcc_status.success(), "gcc failed compiling webview2_embed.c");

    let ar_status = Command::new("ar")
        .args(["rcs"])
        .arg(&lib_path)
        .arg(&obj_path)
        .status()
        .expect("Failed to invoke ar for embedded WebView2Loader shim");
    assert!(ar_status.success(), "ar failed archiving libwebview2_embed.a");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static:+whole-archive=webview2_embed");
}
