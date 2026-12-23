# Installs les.exe, lesd.exe and the settings window les-app.exe from the
# folder of this script, and (re)starts the daemon now and at every login.
# Needs no administrator.
$ErrorActionPreference = 'Stop'
$bin = "$env:LOCALAPPDATA\Programs\logitech-easy-switch"
if (-not (Test-Path "$env:APPDATA\logitech-easy-switch\config.toml")) { throw "missing $env:APPDATA\logitech-easy-switch\config.toml, see README.md" }

Get-Process lesd, les-app -ErrorAction SilentlyContinue | Stop-Process -Force -PassThru | Wait-Process
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item "$PSScriptRoot\les.exe", "$PSScriptRoot\lesd.exe", "$PSScriptRoot\les-app.exe" $bin -Force
Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name lesd -Value "`"$bin\lesd.exe`""

# Lets the daemon show notifications under this name.
$app = 'HKCU:\Software\Classes\AppUserModelId\Blockether.les'
New-Item $app -Force | Out-Null
Set-ItemProperty $app -Name DisplayName -Value 'Easy Switch'

# Start menu
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut("$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Easy Switch.lnk")
$shortcut.TargetPath = "$bin\les-app.exe"
$shortcut.Save()

# Started through WMI so it does not die with this shell.
Invoke-CimMethod Win32_Process -MethodName Create -Arguments @{ CommandLine = "`"$bin\lesd.exe`"" } | Out-Null

# Windows hides new icons behind the arrow next to the clock. Show ours, unless
# the user has decided about it before.
foreach ($try in 1..20) {
    Start-Sleep -Milliseconds 500
    $icon = Get-ChildItem 'HKCU:\Control Panel\NotifyIconSettings' -ErrorAction SilentlyContinue |
        Where-Object { $_.GetValue('ExecutablePath') -like '*\logitech-easy-switch\lesd.exe' }
    if ($icon) { break }
}
$icon | Where-Object { $null -eq $_.GetValue('IsPromoted') } |
    ForEach-Object { Set-ItemProperty $_.PSPath -Name IsPromoted -Value 1 -Type DWord }

& "$bin\les.exe" status
