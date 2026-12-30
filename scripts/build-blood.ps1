# Makes vendor\blood-pictures\backcord_pictures.lib again from vendor\blood-pictures\pictures. Only a change to that Blood
# code needs it. On Windows Blood makes DLLs alone: the linker saves the objects it was given, which become a library.
# -Blood is the folder of blood.exe (0.0.27), -Llvm that of clang.exe, lld-link.exe and llvm-lib.exe (23.1.7).
param([Parameter(Mandatory)][string]$Blood, [Parameter(Mandatory)][string]$Llvm, [string]$Crate = "$PSScriptRoot\..\vendor\blood-pictures", [string]$Cpu = 'x86-64-v3')
$ErrorActionPreference = 'Stop'
$t = "$env:TEMP\backcord-blood-$(Get-Random)"
Copy-Item "$Crate\pictures" $t -Recurse
$env:PATH = "$Llvm;$Blood;$env:PATH"
$env:BLOOD_CC = "$Llvm\clang.exe"
$env:BLOOD_CPU = $Cpu
$env:LLD_REPRODUCE = "$t\objects.tar"
Push-Location $t
try {
  if (-not (Test-Path package.lock)) { blood pkg lock; Copy-Item package.lock "$Crate\pictures" }
  blood build pictures --release --emit cdylib -o pictures.dll
  if ($LASTEXITCODE) { throw 'blood build' }
  New-Item -ItemType Directory objects | Out-Null
  & "$env:SystemRoot\System32\tar.exe" -xf objects.tar -C objects
  $o = Get-ChildItem objects -Recurse -Filter *.o | Where-Object { $_.FullName -match '\\objs\\' } | Sort-Object Name | ForEach-Object { "`"$($_.FullName)`"" }
  Set-Content objects.rsp $o -Encoding ascii
  llvm-lib -nologo "-out:$Crate\backcord_pictures.lib" '@objects.rsp'
  if ($LASTEXITCODE) { throw 'llvm-lib' }
} finally { Pop-Location; Remove-Item $t -Recurse -Force }
(Get-Item "$Crate\backcord_pictures.lib").Length
