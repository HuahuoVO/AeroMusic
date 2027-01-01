# AeroMusic 本地便携工具链环境脚本（所有依赖均位于项目目录下的 .toolchain）
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$Tc = Join-Path $Root ".toolchain"

$env:RUSTUP_HOME = Join-Path $Tc "rustup"
$env:CARGO_HOME = Join-Path $Tc "cargo"
$env:JAVA_HOME = Join-Path $Tc "jdk"
$env:ANDROID_HOME = Join-Path $Tc "android-sdk"
$env:ANDROID_SDK_ROOT = $env:ANDROID_HOME
$env:NDK_HOME = Join-Path $env:ANDROID_HOME "ndk\27.2.12479018"
$env:GRADLE_USER_HOME = Join-Path $Tc "gradle"

$env:PATH = @(
    "$env:CARGO_HOME\bin",
    "$Tc\msys64\mingw64\bin",
    "$env:JAVA_HOME\bin",
    "$env:ANDROID_HOME\cmdline-tools\latest\bin",
    "$env:ANDROID_HOME\platform-tools",
    "$Tc\tauri-cli\node_modules\.bin",
    "$Tc\node",
    $env:PATH
) -join ";"

Write-Host "AeroMusic portable toolchain activated:"
Write-Host "  RUSTUP_HOME      = $env:RUSTUP_HOME"
Write-Host "  CARGO_HOME       = $env:CARGO_HOME"
Write-Host "  JAVA_HOME        = $env:JAVA_HOME"
Write-Host "  ANDROID_HOME     = $env:ANDROID_HOME"
Write-Host "  NDK_HOME         = $env:NDK_HOME"
Write-Host "  GRADLE_USER_HOME = $env:GRADLE_USER_HOME"
