# Build with either the GNU or MSVC Rust toolchain. Only the build step
# needs PowerShell. The finished executable has no external icon files.
$ErrorActionPreference = 'Stop'
$build = Join-Path $PSScriptRoot 'build'
New-Item -ItemType Directory -Path $build -Force | Out-Null
$exe = Join-Path $build 'Finch.exe'
rustc --edition 2021 -C opt-level=s -C strip=symbols -C panic=abort (Join-Path $PSScriptRoot 'source/main.rs') -o $exe
if ($LASTEXITCODE -ne 0) { throw 'Rust build failed' }

if (-not ('FinchResources' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;

public static class FinchResources {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr BeginUpdateResource(string path, bool deleteExisting);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool UpdateResource(IntPtr file, IntPtr type, IntPtr id, ushort lang, byte[] data, int size);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool EndUpdateResource(IntPtr file, bool discard);

    static void Put(IntPtr file, int type, int id, byte[] bytes) {
        if (!UpdateResource(file, (IntPtr)type, (IntPtr)id, 0, bytes, bytes.Length))
            throw new Win32Exception();
    }

    public static void Embed(string path, byte[] ico) {
        IntPtr file = BeginUpdateResource(path, false);
        if (file == IntPtr.Zero) throw new Win32Exception();
        try {
            // RT_GROUP_ICON replaces each ICO entry's file offset with a
            // 16-bit resource ID referring to a separate RT_ICON image.
            int count = BitConverter.ToUInt16(ico, 4);
            byte[] group = new byte[6 + 14 * count];
            Array.Copy(ico, group, 6);
            for (int i = 0; i < count; ++i) {
                int src = 6 + 16 * i, dst = 6 + 14 * i;
                Array.Copy(ico, src, group, dst, 12);
                BitConverter.GetBytes((ushort)(i+1)).CopyTo(group, dst+12);
                byte[] image = new byte[BitConverter.ToInt32(ico, src+8)];
                Array.Copy(ico, BitConverter.ToInt32(ico, src+12), image, 0, image.Length);
                Put(file, 3, i+1, image);
            }
            Put(file, 14, 1, group);
        } catch {
            EndUpdateResource(file, true);
            throw;
        }
        if (!EndUpdateResource(file, false)) throw new Win32Exception();
    }
}
'@
}
[FinchResources]::Embed($exe, [IO.File]::ReadAllBytes((Join-Path $PSScriptRoot 'assets/finch.ico')))
Copy-Item -LiteralPath $exe -Destination (Join-Path $PSScriptRoot 'Finch.exe') -Force
Write-Output 'Built Finch.exe with the embedded Windows icon.'
