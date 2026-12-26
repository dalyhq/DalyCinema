# Собирает установщик: build/apps/DalyCinema-<версия>-<сборка>.exe
#   powershell -File apps/windows/scripts/pack.ps1 [-Build 202612241830] [-Demo https://…] [-NoSetup]
# Нужны .NET SDK 10 и Rust с целью x86_64-pc-windows-msvc.
param([string]$Build = (Get-Date -Format 'yyyyMMddHHmm'), [string]$Demo = 'https://demo-cinema.daly.rest', [switch]$NoSetup)
$ErrorActionPreference = 'Stop'
$env:DOTNET_CLI_TELEMETRY_OPTOUT = 1; $env:DOTNET_NOLOGO = 1
$win = Split-Path $PSScriptRoot; $root = Split-Path (Split-Path $win)
$version = ([xml](Get-Content "$win/App/App.csproj")).SelectSingleNode('//Version').InnerText
$work = "$root/build/windows"; $app = "$work/app"; $out = "$root/build/apps"
# Ход сборки cargo пишет в поток ошибок, и со «Stop» PowerShell 5 принял бы его за сбой: смотрим только на код выхода
function Run([string]$what, [scriptblock]$do) { Write-Host $what; $ErrorActionPreference = 'Continue'; & $do; if ($LASTEXITCODE) { throw "$what — не вышло ($LASTEXITCODE)" } }

# SDK может лежать рядом с исходниками, без установки в систему
$own = Join-Path (Split-Path $root) 'dotnet'
if (Test-Path "$own/dotnet.exe") { $env:PATH = "$own;$env:PATH" }
if (Test-Path $work) { Remove-Item $work -Recurse -Force }
New-Item -ItemType Directory -Force $app, $out | Out-Null
# Шифрованию агента нужен ассемблер NASM; не установлен — берём готовые куски из самого крейта
$env:AWS_LC_SYS_PREBUILT_NASM = 1
Run 'Домашний агент' { cargo build --release -p dalycinema-agent --manifest-path "$root/Cargo.toml" }
Run 'Приложение' { dotnet publish "$win/App" -c Release -o $app "-p:Version=$version" "-p:Build=$Build" "-p:Demo=$Demo" -v q }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$root/target" }
Copy-Item "$target/release/dalycinema-agent.exe" $app
Get-ChildItem $app -Recurse -Include *.pdb, *.xml | Remove-Item
if (!(Test-Path "$app/DalyCinema.pri")) { throw 'в сборку не попал DalyCinema.pri: приложение не откроется' }
if ($NoSetup) { Write-Host "Без установщика: $app"; exit }

Run 'Программа удаления' { dotnet build "$win/Setup" -c Release -o "$work/uninstall" "-p:Version=$version" -v q }
Copy-Item "$work/uninstall/DalyCinemaSetup.exe" "$app/uninstall.exe"
Write-Host 'Сжатие'
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory($app, "$work/app.zip", 'Optimal', $false)
# Прежняя сборка без начинки не должна сойти за готовую
Remove-Item "$win/Setup/obj" -Recurse -Force
Run 'Установщик' { dotnet build "$win/Setup" -c Release -o "$work/setup" "-p:Version=$version" "-p:Payload=$work/app.zip" -v q }
$file = "$out/DalyCinema-$version-$Build.exe"
Copy-Item "$work/setup/DalyCinemaSetup.exe" $file -Force
Write-Host ('Готово: {0} ({1:N0} МБ)' -f $file, ((Get-Item $file).Length / 1MB))
