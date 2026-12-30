# Build with either the GNU or MSVC Rust toolchain. Only the build step
# needs PowerShell. The finished executable has no external icon files.
$ErrorActionPreference = 'Stop'
$build = Join-Path $PSScriptRoot 'build'
New-Item -ItemType Directory -Path $build -Force | Out-Null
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

# Serialize builds so only the tested executable can reach the installed path.
$lock = [IO.File]::Open((Join-Path $build 'update.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
try {
    $source = Join-Path $PSScriptRoot 'source/main.rs'
    $tests = Join-Path $build 'tests.exe'
    $stage = Join-Path $build 'Finch.next.exe'
    $target = Join-Path $PSScriptRoot 'Finch.exe'
    $backup = Join-Path $build 'Finch.previous.bak'

    rustc --edition 2021 --test $source -o $tests
    if ($LASTEXITCODE -ne 0) { throw 'Test build failed' }
    & $tests --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed. Finch was left unchanged.' }

    rustc --edition 2021 -C opt-level=s -C strip=symbols -C panic=abort $source -o $stage
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed' }
    [FinchResources]::Embed($stage, [IO.File]::ReadAllBytes((Join-Path $PSScriptRoot 'assets/finch.ico')))
    # --measure opens the dock offscreen without registering global shortcuts.
    $probe = Start-Process -FilePath $stage -ArgumentList '--measure' -WindowStyle Hidden -PassThru
    if (-not $probe.WaitForExit(15000) -or $probe.ExitCode -ne 0) {
        throw 'Startup check failed. Finch was left unchanged.'
    }

    $expected = (Get-FileHash -LiteralPath $stage -Algorithm SHA256).Hash
    $installed = Test-Path -LiteralPath $target -PathType Leaf
    if ($installed) {
        [IO.File]::Replace($stage, $target, $backup)
    } else {
        [IO.File]::Move($stage, $target)
    }
    try {
        if ((Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -ne $expected) {
            throw 'Installed executable differs from the tested build.'
        }
    } catch {
        if ($installed) { [IO.File]::Replace($backup, $target, $stage) }
        throw
    }
    Write-Output "Verified $target ($expected). Reopen Finch if it was running."
} finally {
    $lock.Dispose()
}
