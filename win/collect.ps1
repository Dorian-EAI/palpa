# 天正逆向 —— Windows 侧一键采集（hands-off）
# 双击 collect.cmd 即可；这个脚本只做三件事：
#   1. 找到天正/AutoCAD 的 .arx 与 .dll（按名字过滤），拷到 win-out\sys\
#   2. 把版本信息、文件清单（含 SHA256）写进 win-out\version.txt
#   3. 打包成 tianz-win-out.zip，放在本文件夹根目录
# 它不会修改任何天正文件，只读。

$ErrorActionPreference = 'SilentlyContinue'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$out  = Join-Path $root 'win-out'
$sys  = Join-Path $out 'sys'
New-Item -ItemType Directory -Force -Path $sys | Out-Null
$log  = Join-Path $out 'version.txt'

"tianz windows kit" | Out-File -Encoding utf8 $log
"date: $(Get-Date -Format o)" | Out-File -Append -Encoding utf8 $log
"computer: $env:COMPUTERNAME  user: $env:USERNAME" | Out-File -Append -Encoding utf8 $log
"os: $((Get-CimInstance Win32_OperatingSystem).Caption) $((Get-CimInstance Win32_OperatingSystem).Version)" |
  Out-File -Append -Encoding utf8 $log

# ── 1. 注册表里的天正/AutoCAD ────────────────────────────────────────────────
"`n[registry]" | Out-File -Append -Encoding utf8 $log
$keys = @(
  'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKLM:\SOFTWARE\Autodesk\AutoCAD\*',
  'HKLM:\SOFTWARE\WOW6432Node\Autodesk\AutoCAD\*',
  'HKCU:\SOFTWARE\Autodesk\AutoCAD\*'
)
$roots = New-Object System.Collections.Generic.List[string]
foreach ($k in $keys) {
  Get-ItemProperty $k | ForEach-Object {
    $name = "$($_.DisplayName)$($_.PSChildName)$($_.InstallLocation)"
    if ($name -match '天正|Tangent|TArch|T20|T21|T22') {
      "$($_.PSPath)" | Out-File -Append -Encoding utf8 $log
      if ($_.InstallLocation) { $roots.Add($_.InstallLocation) }
    }
  }
}
foreach ($guess in @('C:\Tangent', 'C:\Program Files\Tangent', 'C:\Program Files (x86)\Tangent',
                     'D:\Tangent', 'C:\天正', 'D:\天正',
                     'C:\Program Files\Autodesk', 'C:\Program Files (x86)\Autodesk')) {
  if (Test-Path $guess) { $roots.Add($guess) }
}
$roots | Sort-Object -Unique | ForEach-Object { "root: $_" | Out-File -Append -Encoding utf8 $log }

# ── 2. 收集候选文件 ─────────────────────────────────────────────────────────
$pattern = 'tch|tarch|kernal|tangent|天正'
$files = @()
foreach ($r in ($roots | Sort-Object -Unique)) {
  if (-not (Test-Path $r)) { continue }
  $files += Get-ChildItem -Path $r -Recurse -File -Include *.arx, *.dll |
            Where-Object { $_.Name -match $pattern }
}
$files = $files | Sort-Object FullName -Unique

"`n[files]" | Out-File -Append -Encoding utf8 $log
$i = 0
foreach ($f in $files) {
  if ($f.Length -gt 400MB) {
    "skip (too large): $($f.FullName) $([math]::Round($f.Length/1MB))MB" | Out-File -Append -Encoding utf8 $log
    continue
  }
  $i++
  $safe = '{0:D3}_{1}' -f $i, ($f.Name -replace '[^\w\.\-]', '_')
  Copy-Item $f.FullName (Join-Path $sys $safe) -Force
  $hash = (Get-FileHash $f.FullName -Algorithm SHA256).Hash
  "$safe`t$([math]::Round($f.Length/1KB))KB`t$hash`t$($f.FullName)" | Out-File -Append -Encoding utf8 $log
}
"copied: $i file(s)" | Out-File -Append -Encoding utf8 $log

# ── 3. 打包 ─────────────────────────────────────────────────────────────────
$zip = Join-Path $root 'tianz-win-out.zip'
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path $out -DestinationPath $zip -Force

Write-Host ""
Write-Host "=============================================="
Write-Host " 采集完成：$i 个文件"
Write-Host " 打包：$zip"
Write-Host " 把 tianz-win-out.zip 复制回 Mac 即可"
Write-Host "=============================================="
if ($i -eq 0) {
  Write-Host " 没有找到 arx/dll：请确认天正已安装，或用管理员身份重跑。" -ForegroundColor Yellow
}
