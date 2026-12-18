$ErrorActionPreference = 'Stop'
try {
    Add-Type -AssemblyName System.Drawing, System.Runtime.WindowsRuntime
    Add-Type -ReferencedAssemblies System.Drawing @"
using System;
using System.Drawing;
using System.Runtime.InteropServices;
public static class OverlayWindow {
    public delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point point);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    public static IntPtr FindVisibleWindow(uint processId) {
        IntPtr found = IntPtr.Zero;
        EnumWindows(delegate(IntPtr hwnd, IntPtr ignored) {
            uint owner;
            GetWindowThreadProcessId(hwnd, out owner);
            Rect rect;
            if (owner == processId && IsWindowVisible(hwnd) && GetClientRect(hwnd, out rect) && rect.R >= 640 && rect.B >= 360) {
                found = hwnd;
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static Bitmap ContrastCrop(Bitmap image, int left, int top, int width, int height, int threshold) {
        const int scale = 4;
        const int margin = 8;
        var result = new Bitmap(width * scale + margin * 2, height * scale + margin * 2);
        using (var graphics = Graphics.FromImage(result)) {
            graphics.Clear(Color.White);
            for (int y = 0; y < height; y++) {
                for (int x = 0; x < width; x++) {
                    var pixel = image.GetPixel(left + x, top + y);
                    if (Math.Max(pixel.R, Math.Max(pixel.G, pixel.B)) >= threshold) {
                        graphics.FillRectangle(Brushes.Black, margin + x * scale, margin + y * scale, scale, scale);
                    }
                }
            }
        }
        return result;
    }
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
    function Recognize-Image($image) {
        $memory = [IO.MemoryStream]::new()
        try {
            $image.Save($memory, [Drawing.Imaging.ImageFormat]::Bmp)
            $memory.Position = 0
            $stream = [System.IO.WindowsRuntimeStreamExtensions]::AsRandomAccessStream($memory)
            try {
                $decoder = Await-Operation ($decoderType::CreateAsync($stream)) $decoderType
                $bitmap = Await-Operation ($decoder.GetSoftwareBitmapAsync()) $bitmapType
                try {
                    Await-Operation ($engine.RecognizeAsync($bitmap)) $resultType
                } finally { $bitmap.Dispose() }
            } finally { $stream.Dispose() }
        } finally { $memory.Dispose() }
    }
    function Parse-Loss($text) {
        $match = [regex]::Match($text, '(?i)\bPACKET\s*LOSS\s*[:|]?\s*(\d{1,3}(?:[.,]\d+)?|[OØ])\s*(?:%|[0O]\s*/\s*[0O])')
        if ($match.Success) {
            $value = $match.Groups[1].Value
            if ($value -match '^[OØ]$') { return '0' }
            return $value
        }
        return ''
    }

    function Read-LossCrop($image, $left, $top, $width, $height, $threshold = 95) {
        $crop = [OverlayWindow]::ContrastCrop($image, $left, $top, $width, $height, $threshold)
        try {
            $result = Recognize-Image $crop
            Parse-Loss (($result.Lines | ForEach-Object { $_.Text }) -join ' ')
        } finally { $crop.Dispose() }
    }

    function Overlay-Phase($text) {
        if ($text -match '(?i)\b(?:MATCH COMPLETE|MATCH SUMMARY|RETURN TO LOBBY|BACK TO LOBBY)\b') { return 'postmatch' }
        if ($text -match '(?i)\b(?:SIGNING IN|CONNECTING TO ONLINE SERVICES|FETCHING ONLINE PROFILE)\b') { return 'signing-in' }
        if ($text -match '(?i)\b(?:SEARCHING FOR (?:A )?MATCH|LOOKING FOR (?:A )?MATCH|MATCHMAKING IN PROGRESS)\b') { return 'matchmaking' }
        if ($text -match '(?i)\b(?:WAITING FOR (?:MORE )?PLAYERS|MATCH STARTING IN)\b') { return 'pregame' }
        return ''
    }

    function Read-Overlay($image, [bool]$foreground = $false) {
        $result = Recognize-Image $image
        $text = ($result.Lines | ForEach-Object { $_.Text }) -join ' '
        $phase = Overlay-Phase $text
        if ($foreground -and $phase -ne '') { [Console]::WriteLine("PHASE|" + $phase) }
        $latency = [regex]::Match($text, '(?i)\b(?:PING|SERVER\s+LATENCY|LATENCY)\s*[:|]?\s*(\d{1,4}(?:[.,]\d+)?)\s*MS\b')
        # Ping / packet loss drive match detection — keep that path identical to the
        # pre-FPS worker, then best-effort FPS/VRAM without blocking SAMPLE.
        $loss = Parse-Loss $text
        $words = $null
        if ($loss -eq '') {
            $words = @($result.Lines | ForEach-Object { $_.Words } | Sort-Object { $_.BoundingRect.X })
            foreach ($packet in $words) {
                if ($packet.Text -ne 'PACKET') { continue }
                $label = $packet.BoundingRect
                $lossWord = $words | Where-Object {
                    $_.Text -match '^LOSS[:|]?$' -and
                    [Math]::Abs($_.BoundingRect.Y - $label.Y) -le 4 -and
                    $_.BoundingRect.X -ge ($label.X + $label.Width - 1) -and
                    $_.BoundingRect.X -le ($label.X + $label.Width + $label.Height * 2)
                } | Select-Object -First 1
                if ($null -eq $lossWord) { continue }
                $lastWord = $lossWord.BoundingRect
                $left = [Math]::Max(0, [int]$label.X - 4)
                $top = [Math]::Max(0, [int][Math]::Min($label.Y, $lastWord.Y) - 6)
                $height = [Math]::Min($image.Height - $top, [int][Math]::Max($label.Height, $lastWord.Height) + 15)
                $right = [Math]::Min($image.Width, [int]($lastWord.X + $lastWord.Width + 3.8 * $lastWord.Height))
                if ($height -gt 0 -and $right -gt $left) {
                    $loss = Read-LossCrop $image $left $top ($right - $left) $height
                }
                if ($loss -ne '') { break }
            }
        }
        if ($loss -eq '') {
            # Some frames omit the label entirely. Retry the HUD's first row, within the OCR size limit.
            $loss = Read-LossCrop $image 0 0 ([Math]::Min(640, $image.Width)) ([Math]::Min(26, $image.Height))
        }
        if ($loss -eq '') {
            $loss = Read-LossCrop $image 0 0 ([Math]::Min(640, $image.Width)) ([Math]::Min(26, $image.Height)) 70
        }
        $fpsValue = ''
        $vramValue = ''
        # Cheap FPS/VRAM from the already-recognized top strip whenever we are not on a
        # lobby/phase screen — do not wait for ping/loss or match detection will starve FPS.
        if ($phase -eq '') {
            $fps = [regex]::Match($text, '(?i)\bFPS\s*[:|]?\s*(\d{2,3}(?:[.,]\d+)?)')
            if ($fps.Success) {
                $fpsValue = $fps.Groups[1].Value
            } else {
                # "<n> FPS" can grab the previous HUD field (ping) when the FPS value itself
                # was not read, so require a plausible FPS that is not the ping reading.
                $before = [regex]::Match($text, '(?i)(\d{2,3}(?:[.,]\d+)?)\s*FPS\b')
                if ($before.Success) {
                    $candidate = [double]($before.Groups[1].Value -replace ',', '.')
                    $isPing = $latency.Success -and ([double]($latency.Groups[1].Value -replace ',', '.') -eq $candidate)
                    if ($candidate -ge 20 -and -not $isPing) { $fpsValue = $before.Groups[1].Value }
                }
            }
            $vramPct = [regex]::Match($text, '(?i)\bVRAM\s*USAGE\s*[:|]?\s*(\d{1,3}(?:[.,]\d+)?)\s*%')
            $vramGb = [regex]::Match($text, '(?i)\bVRAM\s*USAGE\s*[:|]?\s*(\d{1,3}(?:[.,]\d+)?)\s*(?:GB|G)\b')
            if ($vramPct.Success) {
                $vramValue = ($vramPct.Groups[1].Value -replace ',', '.') + '%'
            } elseif ($vramGb.Success) {
                $vramValue = ($vramGb.Groups[1].Value -replace ',', '.') + 'GB'
            }
        }
        # Geometry near the FPS label is heavier — only when the HUD already looks in-match.
        $budgetFps = ($phase -eq '') -and ($latency.Success -or $loss -ne '') -and ($fpsValue -eq '')
        if ($budgetFps) {
            try {
                if ($null -eq $words) {
                    $words = @($result.Lines | ForEach-Object { $_.Words } | Sort-Object { $_.BoundingRect.X })
                }
                foreach ($fpsWord in $words) {
                    if ($fpsWord.Text -notmatch '^(?i)FPS[:|]?$') { continue }
                    $box = $fpsWord.BoundingRect
                    $near = $words | Where-Object {
                        $_.Text -match '^\d{1,4}(?:[.,]\d+)?$' -and
                        [Math]::Abs(($_.BoundingRect.Y + $_.BoundingRect.Height / 2) - ($box.Y + $box.Height / 2)) -le ($box.Height * 1.6) -and
                        (
                            ($_.BoundingRect.X -ge ($box.X + $box.Width - 2) -and $_.BoundingRect.X -le ($box.X + $box.Width + $box.Height * 4)) -or
                            ($_.BoundingRect.X + $_.BoundingRect.Width -le ($box.X + 2) -and ($box.X - ($_.BoundingRect.X + $_.BoundingRect.Width)) -le ($box.Height * 4))
                        )
                    } | Sort-Object {
                        [Math]::Abs(($_.BoundingRect.X + $_.BoundingRect.Width / 2) - ($box.X + $box.Width / 2))
                    } | Select-Object -First 1
                    if ($null -ne $near) {
                        $candidate = [double]($near.Text -replace ',', '.')
                        # Instantaneous CoD FPS is usually 20–400; reject tiny HUD noise.
                        if ($candidate -ge 20 -and $candidate -le 400) {
                            $fpsValue = $near.Text
                            break
                        }
                    }
                }
            } catch {
                # Keep any cheap regex FPS already found.
            }
        }
        [Console]::WriteLine("SAMPLE|" + $latency.Groups[1].Value + "|" + $loss + "|" + $fpsValue + "|" + $vramValue)
        # Match end still keys off ping/loss HUD only — heavy FPS geometry stays match-gated.
        if ($foreground -and !$latency.Success -and $loss -eq '') {
            [Console]::WriteLine('HUD_ABSENT')
        }
    }

    # Exercise WinRT initialization and recognition without capturing a user's screen.
    if ($env:PACKETBOSS_OCR_SELF_TEST -eq '1') {
        if ((Overlay-Phase 'SEARCHING FOR A MATCH') -ne 'matchmaking' -or
            (Overlay-Phase 'WAITING FOR MORE PLAYERS') -ne 'pregame' -or
            (Overlay-Phase 'FETCHING ONLINE PROFILE') -ne 'signing-in' -or
            (Overlay-Phase 'RETURN TO LOBBY') -ne 'postmatch' -or
            (Overlay-Phase 'PING: 20 MS') -ne '') {
            throw 'Overlay phase recognition self-test failed'
        }
        $image = [Drawing.Bitmap]::new(1200, 90)
        $graphics = [Drawing.Graphics]::FromImage($image)
        $font = [Drawing.Font]::new('Arial', 32)
        try {
            $graphics.Clear([Drawing.Color]::Black)
            $graphics.DrawString('SERVER LATENCY: 42 MS    PACKET LOSS: 24 %    FPS 120    VRAM USAGE 48 %', $font, [Drawing.Brushes]::White, 5, 5)
            Read-Overlay $image
            $graphics.Clear([Drawing.Color]::Black)
            $graphics.DrawString('PING: 57 MS    PACKET LOSS: 24 %    FPS: 90    VRAM USAGE: 6.5 GB', $font, [Drawing.Brushes]::White, 5, 5)
            Read-Overlay $image
            $graphics.Clear([Drawing.Color]::Black)
            $graphics.DrawString('INPUT LATENCY: 15 MS    PACKET LOSS: 24 %', $font, [Drawing.Brushes]::White, 5, 5)
            Read-Overlay $image
            $graphics.Clear([Drawing.Color]::Black)
            Read-Overlay $image
            $graphics.DrawString('RETURN TO LOBBY', $font, [Drawing.Brushes]::White, 5, 5)
            Read-Overlay $image $true
        } finally { $font.Dispose(); $graphics.Dispose(); $image.Dispose() }
        return
    }
    [Console]::WriteLine('READY')
    while ($true) {
        $process = Get-Process -Name 'cod' -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($null -ne $process) {
            $window = [OverlayWindow]::FindVisibleWindow([uint32]$process.Id)
            $rect = New-Object OverlayWindow+Rect
            $origin = New-Object OverlayWindow+Point
            if ($window -ne [IntPtr]::Zero -and [OverlayWindow]::GetClientRect($window, [ref]$rect) -and
                [OverlayWindow]::ClientToScreen($window, [ref]$origin) -and $rect.R -gt 0 -and $rect.B -gt 0) {
                $width = [Math]::Min($rect.R, $engineType::MaxImageDimension)
                # Keep the original top-row crop — taller strips hurt ping/loss OCR and match detect.
                $height = [Math]::Min(160, [Math]::Max(48, [int]($rect.B * 0.075)))
                $image = [Drawing.Bitmap]::new($width, $height)
                try {
                    $graphics = [Drawing.Graphics]::FromImage($image)
                    try {
                        $graphics.CopyFromScreen($origin.X, $origin.Y, 0, 0, $image.Size)
                    } finally { $graphics.Dispose() }
                    Read-Overlay $image ($window -eq [OverlayWindow]::GetForegroundWindow())
                } catch {
                    [Console]::WriteLine('SAMPLE||||')
                } finally { $image.Dispose() }
            }
        }
        Start-Sleep -Milliseconds 1000
    }
} catch {
    [Console]::WriteLine('ERROR|' + ($_.Exception.Message -replace '[\r\n]', ' '))
}
