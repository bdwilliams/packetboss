$ErrorActionPreference = 'Stop'
try {
    Add-Type -AssemblyName System.Drawing, System.Runtime.WindowsRuntime
    Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class OverlayWindow {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point point);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
    [void][OverlayWindow]::SetProcessDPIAware()
    $decoderType = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics.Imaging, ContentType=WindowsRuntime]
    $bitmapType = [Windows.Graphics.Imaging.SoftwareBitmap, Windows.Graphics.Imaging, ContentType=WindowsRuntime]
    $resultType = [Windows.Media.Ocr.OcrResult, Windows.Media.Ocr, ContentType=WindowsRuntime]
    $engineType = [Windows.Media.Ocr.OcrEngine, Windows.Media.Ocr, ContentType=WindowsRuntime]
    $language = [Windows.Globalization.Language, Windows.Globalization, ContentType=WindowsRuntime]::new('en-US')
    $engine = $engineType::TryCreateFromLanguage($language)
    if ($null -eq $engine) { throw 'Install the Windows English OCR language capability.' }
    $asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
        $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and
        $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
    } | Select-Object -First 1
    function Await-Operation($operation, [Type]$result) {
        $task = $asTask.MakeGenericMethod($result).Invoke($null, @($operation))
        $task.GetAwaiter().GetResult()
    }
    function Read-Overlay($image) {
        $memory = [IO.MemoryStream]::new()
        try {
            $image.Save($memory, [Drawing.Imaging.ImageFormat]::Bmp)
            $memory.Position = 0
            $stream = [System.IO.WindowsRuntimeStreamExtensions]::AsRandomAccessStream($memory)
            try {
                $decoder = Await-Operation ($decoderType::CreateAsync($stream)) $decoderType
                $bitmap = Await-Operation ($decoder.GetSoftwareBitmapAsync()) $bitmapType
                try {
                    $result = Await-Operation ($engine.RecognizeAsync($bitmap)) $resultType
                    $text = ($result.Lines | ForEach-Object { $_.Text }) -join ' '
                    $latency = [regex]::Match($text, '(?i)\b(?:PING|SERVER\s+LATENCY)\s*[:|]?\s*(\d{1,4}(?:[.,]\d+)?)\s*MS\b')
                    $loss = [regex]::Match($text, '(?i)\bPACKET\s*LOSS\s*[:|]?\s*(\d{1,3}(?:[.,]\d+)?)\s*(?:%|0\s*/\s*0)')
                    [Console]::WriteLine("SAMPLE|" + $latency.Groups[1].Value + "|" + $loss.Groups[1].Value)
                } finally { $bitmap.Dispose() }
            } finally { $stream.Dispose() }
        } finally { $memory.Dispose() }
    }
    # Exercise WinRT initialization and recognition without capturing a user's screen.
    if ($env:PACKETBOSS_OCR_SELF_TEST -eq '1') {
        $image = [Drawing.Bitmap]::new(1200, 90)
        $graphics = [Drawing.Graphics]::FromImage($image)
        $font = [Drawing.Font]::new('Arial', 32)
        try {
            $graphics.Clear([Drawing.Color]::Black)
            $graphics.DrawString('SERVER LATENCY: 42 MS    PACKET LOSS: 24 %', $font, [Drawing.Brushes]::White, 5, 5)
            Read-Overlay $image
            $graphics.Clear([Drawing.Color]::Black)
            $graphics.DrawString('PING: 57 MS    PACKET LOSS: 24 %', $font, [Drawing.Brushes]::White, 5, 5)
            Read-Overlay $image
            $graphics.Clear([Drawing.Color]::Black)
            $graphics.DrawString('INPUT LATENCY: 15 MS    PACKET LOSS: 24 %', $font, [Drawing.Brushes]::White, 5, 5)
            Read-Overlay $image
        } finally { $font.Dispose(); $graphics.Dispose(); $image.Dispose() }
        return
    }
    [Console]::WriteLine('READY')
    while ($true) {
        $window = [OverlayWindow]::GetForegroundWindow()
        [uint32]$owner = 0
        [void][OverlayWindow]::GetWindowThreadProcessId($window, [ref]$owner)
        $process = Get-Process -Id $owner -ErrorAction SilentlyContinue
        if ($null -ne $process -and $process.ProcessName -eq 'cod') {
            $rect = New-Object OverlayWindow+Rect
            $origin = New-Object OverlayWindow+Point
            if ([OverlayWindow]::GetClientRect($window, [ref]$rect) -and
                [OverlayWindow]::ClientToScreen($window, [ref]$origin) -and $rect.R -gt 0 -and $rect.B -gt 0) {
                $width = [Math]::Min($rect.R, $engineType::MaxImageDimension)
                $height = [Math]::Min(160, [Math]::Max(48, [int]($rect.B * 0.075)))
                $image = [Drawing.Bitmap]::new($width, $height)
                try {
                    $graphics = [Drawing.Graphics]::FromImage($image)
                    try {
                        $graphics.CopyFromScreen($origin.X, $origin.Y, 0, 0, $image.Size)
                    } finally { $graphics.Dispose() }
                    if ([OverlayWindow]::GetForegroundWindow() -eq $window) { Read-Overlay $image }
                } catch {
                    [Console]::WriteLine('SAMPLE||')
                } finally { $image.Dispose() }
            }
        }
        Start-Sleep -Milliseconds 1000
    }
} catch {
    [Console]::WriteLine('ERROR|' + ($_.Exception.Message -replace '[\r\n]', ' '))
}
