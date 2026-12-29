# Compares Mite with the Photos app of Windows: how long it takes from starting the
# program until the picture is on the screen, and the memory it needs then.
#
#   powershell -ExecutionPolicy Bypass -File tools\benchmark.ps1 -Mite .\target\release\mite.exe
#
# The picture is of one colour that nothing else has, and the screen is looked at until
# it is there, in the same way for both. Do not touch anything meanwhile. Nothing is
# measured if Photos is open already.
#Requires -PSEdition Desktop
param([Parameter(Mandatory)][string]$Mite, [int]$Runs = 7)
$ErrorActionPreference = 'Stop'

Add-Type -ReferencedAssemblies System.Drawing @'
using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
public static class Look {
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr w);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr w, IntPtr dc);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("gdi32.dll")] static extern bool StretchBlt(IntPtr a, int x, int y, int w, int h, IntPtr b, int u, int v, int m, int n, int op);
    [DllImport("gdi32.dll")] static extern int SetStretchBltMode(IntPtr dc, int mode);
    static Bitmap small = new Bitmap(96, 54, PixelFormat.Format32bppRgb);
    static Look() { SetProcessDPIAware(); }
    // How much of the screen has the colour of the picture.
    public static double Seen() {
        using (Graphics g = Graphics.FromImage(small)) {
            IntPtr to = g.GetHdc(), from = GetDC(IntPtr.Zero);
            SetStretchBltMode(to, 3);
            StretchBlt(to, 0, 0, 96, 54, from, 0, 0, GetSystemMetrics(0), GetSystemMetrics(1), 0xCC0020);
            ReleaseDC(IntPtr.Zero, from);
            g.ReleaseHdc(to);
        }
        int n = 0;
        for (int y = 0; y < 54; y++) for (int x = 0; x < 96; x++) {
            Color c = small.GetPixel(x, y);
            if (Math.Abs(c.R - 230) < 14 && c.G < 26 && Math.Abs(c.B - 120) < 14) n++;
        }
        return n / (96.0 * 54);
    }
    delegate bool Each(IntPtr w, IntPtr x);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr x);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr w, out int id);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr w, IntPtr after, int x, int y, int cx, int cy, int flags);
    // Milliseconds until the picture is there. What is started by a script opens behind
    // other windows: this brings it to the front.
    public static long Wait(string process, Stopwatch clock) {
        bool raised = false;
        while (clock.ElapsedMilliseconds < 15000) {
            if (!raised) {
                foreach (Process p in Process.GetProcessesByName(process)) {
                    int id = p.Id;
                    EnumWindows((w, x) => {
                        int owner;
                        GetWindowThreadProcessId(w, out owner);
                        if (owner == id && IsWindowVisible(w)) raised |= SetWindowPos(w, new IntPtr(-1), 0, 0, 0, 0, 0x13);
                        return true;
                    }, IntPtr.Zero);
                }
            }
            if (Seen() > 0.05) return clock.ElapsedMilliseconds;
        }
        throw new Exception(process + " has not shown the picture.");
    }
    public static void Paint(string file) {
        using (Bitmap b = new Bitmap(4000, 3000)) using (Graphics g = Graphics.FromImage(b)) {
            g.Clear(Color.FromArgb(230, 10, 120));
            b.Save(file, ImageFormat.Jpeg);
        }
    }
}
'@

$folder = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) "mite-benchmark-$PID")
$picture = Join-Path $folder 'picture.jpg'
[Look]::Paint($picture)
# A copy with settings of its own: those of the user stay as they are.
Copy-Item $Mite "$folder\mite-benchmark.exe"
Copy-Item (Join-Path (Split-Path $Mite) 'mite.icons') $folder
New-Item -ItemType Directory "$folder\data" | Out-Null
Set-Content "$folder\data\settings.txt" 'icons=1'

function Measure-Program($name, $process, $start) {
    if (Get-Process $process -ErrorAction SilentlyContinue) { throw "$name is open already." }
    if ([Look]::Seen() -gt 0.01) { throw 'Something on the screen has the colour of the picture.' }
    $times = @(); $memory = @()
    foreach ($run in 0..$Runs) {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        & $start
        $time = [Look]::Wait($process, $clock)
        Start-Sleep 2
        $all = Get-Process $process
        # The first run only brings the files into memory.
        if ($run) {
            $times += $time
            $memory += ($all | ForEach-Object {
                (Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($_.Id)").WorkingSetPrivate
            } | Measure-Object -Sum).Sum / 1MB
        }
        $all | Stop-Process -Force
        while ([Look]::Seen() -gt 0.01 -or (Get-Process $process -ErrorAction SilentlyContinue)) { Start-Sleep -Milliseconds 100 }
        Start-Sleep -Milliseconds 400
    }
    $middle = { param($all) ($all | Sort-Object)[[int][Math]::Floor($all.Count / 2)] }
    '{0,-16} picture after {1,5:N0} ms ({2}), memory {3,4:N0} MB' -f $name, (& $middle $times), ($times -join ' '), (& $middle $memory)
}

try {
    Measure-Program 'Mite' 'mite-benchmark' { Start-Process "$folder\mite-benchmark.exe" "`"$picture`"" }
    Measure-Program 'Windows Photos' 'Photos' { Start-Process "ms-photos:viewer?fileName=$picture" }
    $package = Get-AppxPackage Microsoft.Windows.Photos
    'Windows Photos {0}: {1:N0} MB on the disk' -f $package.Version, ((Get-ChildItem $package.InstallLocation -Recurse -File | Measure-Object Length -Sum).Sum / 1MB)
} finally {
    Get-Process 'mite-benchmark' -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep 1
    Remove-Item -Recurse -Force $folder
}
