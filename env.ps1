# HOI4 FleetForge 开发环境脚本
# 用法：在 PowerShell 中执行  . .\env.ps1   (注意前面的点，用于设置当前会话环境变量)
$env:RUSTUP_HOME = "D:\Development\rust\rustup"
$env:CARGO_HOME  = "D:\Development\rust\cargo"
$env:Path        = "D:\Development\rust\cargo\bin;$env:Path"
Write-Host "Rust 环境已就绪: RUSTUP_HOME=$env:RUSTUP_HOME  CARGO_HOME=$env:CARGO_HOME"
