# 打包便携版到 dist\HOI4 Fleet Forge\（需先执行 cargo build --release -p hoi4-fleetforge）
$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$exe = Join-Path $root "target\release\hoi4-fleetforge.exe"
if (-not (Test-Path $exe)) { throw "未找到 release 构建：$exe，请先运行 cargo build --release -p hoi4-fleetforge" }
$dist = Join-Path $root "dist\HOI4 Fleet Forge"
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dist | Out-Null
Copy-Item $exe (Join-Path $dist "HOI4 FleetForge.exe")
Copy-Item (Join-Path $root "resources") (Join-Path $dist "resources") -Recurse
Copy-Item (Join-Path $root "README.txt") (Join-Path $dist "README.txt")
Copy-Item (Join-Path $root "LICENSE") (Join-Path $dist "LICENSE")
New-Item -ItemType Directory -Force -Path (Join-Path $dist "userdata\templates") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $dist "userdata\logs") | Out-Null
Write-Host "已打包到：$dist"
Get-ChildItem $dist -Recurse -File | ForEach-Object {
    "{0,10}  {1}" -f $_.Length, $_.FullName.Substring($dist.Length + 1)
}
