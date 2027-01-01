# 构建 Android APK（需先在 .toolchain 下准备 JDK + Android SDK + NDK，并安装 Rust android target）
. (Join-Path $PSScriptRoot "setup-env.ps1")
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root
rustup target add aarch64-linux-android armv7-linux-androideabi
cargo tauri android init
cargo tauri android build --apk
