# Turns liquid.hlsl into the bytecode that's built into the exe. Needs the Windows SDK; building OpenNotch doesn't.
$fxc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\fxc.exe" | Sort-Object FullName | Select-Object -Last 1
$out = New-Item -ItemType Directory -Force "$PSScriptRoot\shaders"
foreach ($s in @('corner', 'vs_4_0'), @('quarter', 'ps_4_0'), @('blur', 'ps_4_0'), @('glass', 'ps_4_0'), @('other', 'ps_4_0')) {
    & $fxc.FullName /nologo /O3 /Qstrip_debug /Qstrip_reflect /T $s[1] /E $s[0] /Fo "$out\$($s[0]).cso" "$PSScriptRoot\liquid.hlsl"
    if ($LASTEXITCODE) { exit 1 }
}
