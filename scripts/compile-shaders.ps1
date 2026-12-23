# Compiles GPUI's shaders, which a Windows build made on a Mac needs ready-made
# in app/shaders. Run it on Windows after every GPUI update:
#   compile-shaders.ps1 <path to gpui_renderer_d3d11/src/shaders.hlsl> <output folder>
# Uses the shader compiler that is part of Windows, so there is nothing to install.
param([Parameter(Mandatory)] $Source, [Parameter(Mandatory)] $Out)
$ErrorActionPreference = 'Stop'

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class D3D {
    [DllImport("d3dcompiler_47.dll", CharSet = CharSet.Ansi)]
    public static extern int D3DCompile(byte[] source, UIntPtr length, string name, IntPtr defines,
        IntPtr include, string entry, string target, uint flags, uint effectFlags,
        out IntPtr code, out IntPtr errors);
    [DllImport("d3dcompiler_47.dll", CharSet = CharSet.Unicode)]
    public static extern int D3DWriteBlobToFile(IntPtr blob, string path, bool overwrite);
}
'@

$OptimizationLevel3 = 1 -shl 15
$bytes = [IO.File]::ReadAllBytes((Resolve-Path $Source))
$Out = (New-Item -ItemType Directory -Force $Out).FullName

foreach ($module in 'quad', 'opaque_quad', 'shadow', 'path_tile', 'underline', 'monochrome_sprite', 'subpixel_sprite', 'polychrome_sprite') {
    foreach ($stage in @('vertex', 'vs'), @('fragment', 'ps')) {
        $entry = "${module}_$($stage[0])"
        $file = Join-Path $Out "${module}_$($stage[1]).cso"
        $code = [IntPtr]::Zero
        $errors = [IntPtr]::Zero
        $result = [D3D]::D3DCompile($bytes, [UIntPtr]::new($bytes.Length), 'shaders.hlsl', [IntPtr]::Zero,
            [IntPtr]::Zero, $entry, "$($stage[1])_4_1", $OptimizationLevel3, 0, [ref] $code, [ref] $errors)
        if ($result -ne 0) {
            if ($errors -ne [IntPtr]::Zero) { $null = [D3D]::D3DWriteBlobToFile($errors, "$file.errors.txt", $true) }
            throw "$entry failed: 0x$($result.ToString('X8')), see $file.errors.txt"
        }
        if ([D3D]::D3DWriteBlobToFile($code, $file, $true) -ne 0) { throw "cannot write $file" }
        "$entry -> $file"
    }
}
