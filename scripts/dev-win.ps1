# 启动 Windows Tauri 2 开发模式（使用本文件夹内工具链）
. (Join-Path $PSScriptRoot "setup-env.ps1")
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root
cargo tauri dev
