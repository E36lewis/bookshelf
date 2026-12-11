param(
    [Parameter(Mandatory)] [string] $Exe,
    [Parameter(Mandatory)] [string] $Out,
    [string] $WindowTitle = 'Bookshelf Preview'
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;

public static class Win
{
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr window, int attribute, out RECT rect, int size);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out RECT rect);

    public static void Snap(IntPtr window, string path)
    {
        RECT all, frame;
        GetWindowRect(window, out all);
        if (DwmGetWindowAttribute(window, 9 /* DWMWA_EXTENDED_FRAME_BOUNDS */, out frame, Marshal.SizeOf(typeof(RECT))) != 0) frame = all;
        using (var full = new Bitmap(all.Right - all.Left, all.Bottom - all.Top, PixelFormat.Format32bppArgb))
        {
            using (var g = Graphics.FromImage(full))
            {
                IntPtr dc = g.GetHdc();
                PrintWindow(window, dc, 2);
                g.ReleaseHdc(dc);
            }
            var crop = new Rectangle(frame.Left - all.Left, frame.Top - all.Top, frame.Right - frame.Left, frame.Bottom - frame.Top);
            using (var shot = full.Clone(crop, full.PixelFormat)) shot.Save(path, ImageFormat.Png);
        }
    }

    public static int CountNear(int x, int y, int width, int height, int r, int g, int b, int tolerance)
    {
        using (var shot = new Bitmap(width, height, PixelFormat.Format32bppArgb))
        {
            using (var g2 = Graphics.FromImage(shot)) g2.CopyFromScreen(x, y, 0, 0, new Size(width, height));
            var data = shot.LockBits(new Rectangle(0, 0, width, height), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
            var bytes = new byte[data.Stride * height];
            Marshal.Copy(data.Scan0, bytes, 0, bytes.Length);
            shot.UnlockBits(data);
            var count = 0;
            for (var row = 0; row < height; row++)
            {
                for (var col = 0; col < width; col++)
                {
                    var i = row * data.Stride + col * 4; // blue, green, red, alpha
                    if (Math.Abs(bytes[i + 2] - r) <= tolerance && Math.Abs(bytes[i + 1] - g) <= tolerance && Math.Abs(bytes[i] - b) <= tolerance) count++;
                }
            }
            return count;
        }
    }
}
"@
Add-Type -Path (Join-Path $PSScriptRoot 'RealInput.cs')

$A = [Windows.Automation.AutomationElement]
$Scope = [Windows.Automation.TreeScope]
$failures = New-Object System.Collections.Generic.List[string]
New-Item -ItemType Directory -Force $Out | Out-Null
Write-Host ("Screen: {0}" -f [System.Windows.Forms.Screen]::PrimaryScreen.Bounds)

function Start-Bookshelf([string[]] $Arguments) {
    $app = Start-Process $Exe -ArgumentList $Arguments -PassThru
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $mine = New-Object Windows.Automation.AndCondition(
        (New-Object Windows.Automation.PropertyCondition($A::ProcessIdProperty, $app.Id)),
        (New-Object Windows.Automation.PropertyCondition($A::NameProperty, $WindowTitle)))
    $found = $null
    while ($clock.Elapsed.TotalSeconds -lt 90 -and -not $app.HasExited -and -not $found) {
        $found = $A::RootElement.FindFirst($Scope::Children, $mine)
        if (-not $found) { Start-Sleep -Milliseconds 300 }
    }
    if (-not $found) { throw "No window for $Arguments" }
    $script:app = $app
    $script:hwnd = [IntPtr]$found.Current.NativeWindowHandle
    $script:window = $found
}

function Stop-Bookshelf {
    if ($script:app -and -not $script:app.HasExited) { Stop-Process -Id $script:app.Id -Force }
    Start-Sleep -Milliseconds 500
}

function Find-Id([string] $Id, [int] $Seconds = 15) {
    $condition = New-Object Windows.Automation.PropertyCondition($A::AutomationIdProperty, $Id)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $found = $script:window.FindFirst($Scope::Descendants, $condition)
        if ($found) { return $found }
        Start-Sleep -Milliseconds 250
    } while ($clock.Elapsed.TotalSeconds -lt $Seconds)
    throw "Nothing with the automation id '$Id' after $Seconds s"
}

function Wait-Name([string] $Id, [string] $Like, [int] $Seconds = 15) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $name = (Find-Id $Id $Seconds).Current.Name
        if ($name -like $Like) { return $name }
        Start-Sleep -Milliseconds 250
    } while ($clock.Elapsed.TotalSeconds -lt $Seconds)
    throw "'$Id' says '$name', not '$Like'"
}

function List-Items([string] $Id) {
    $list = Find-Id $Id
    $isItem = New-Object Windows.Automation.PropertyCondition($A::ControlTypeProperty, [Windows.Automation.ControlType]::ListItem)
    return @($list.FindAll($Scope::Descendants, $isItem))
}

function Shelf-Cards {
    $grid = Find-Id 'ShelfList'
    $isCard = New-Object Windows.Automation.PropertyCondition($A::AutomationIdProperty, 'BookCard')
    return @($grid.FindAll($Scope::Descendants, $isCard))
}

function Wait-Cards([int] $Count, [int] $Seconds = 5) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $now = (Shelf-Cards).Count
        if ($now -eq $Count) { return }
        Start-Sleep -Milliseconds 250
    } while ($clock.Elapsed.TotalSeconds -lt $Seconds)
    throw "$now cards, not $Count"
}

function Card-Boxes {
    return @(Shelf-Cards | ForEach-Object { $_.Current.BoundingRectangle } | Sort-Object { [int]$_.Y }, { [int]$_.X })
}

function Is-Selected([string] $Id) {
    (Find-Id $Id).GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Current.IsSelected
}

function Resize-Window([double] $Width, [double] $Height) {
    $script:window.GetCurrentPattern([Windows.Automation.TransformPattern]::Pattern).Resize($Width, $Height)
    Start-Sleep -Seconds 1
}

function Keys([string] $Keys) {
    [Win]::SetForegroundWindow($script:hwnd) | Out-Null
    Start-Sleep -Milliseconds 150
    [RealInput]::Send($Keys)
    Start-Sleep -Milliseconds 700
}

function Snap([string] $Name) {
    Start-Sleep -Milliseconds 600
    [Win]::Snap($script:hwnd, (Join-Path $Out "$Name.png"))
}

function Step([string] $Name, [scriptblock] $Body) {
    try {
        & $Body
        Write-Host "ok    $Name"
    }
    catch {
        Write-Host "FAIL  $Name : $_"
        $failures.Add("$Name : $_")
        try { Snap "fail-$($Name -replace '[^\w-]', '_')" } catch { }
    }
}

function Type-Now([string] $Keys) {
    [Win]::SetForegroundWindow($script:hwnd) | Out-Null
    Start-Sleep -Milliseconds 150
    [RealInput]::Send($Keys)
}

function Editor-Pattern {
    (Find-Id 'Editor').GetCurrentPattern([Windows.Automation.TextPattern]::Pattern)
}

function Editor-Text {
    ((Editor-Pattern).DocumentRange.GetText(-1) -replace "`r`n?", "`n").TrimEnd()
}

function Wait-EditorEnd([string] $End, [int] $Seconds = 10) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $text = Editor-Text
        if ($text.EndsWith($End, [StringComparison]::Ordinal)) { return $text }
        Start-Sleep -Milliseconds 250
    } while ($clock.Elapsed.TotalSeconds -lt $Seconds)
    $tail = if ($text.Length -gt 60) { $text.Substring($text.Length - 60) } else { $text }
    throw "the text ends '...$tail', not '...$End'"
}

function Focused-Id {
    [Windows.Automation.AutomationElement]::FocusedElement.Current.AutomationId
}

function Wait-Focused([string] $Id, [int] $Seconds = 5) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $now = Focused-Id
        if ($now -eq $Id) { return }
        Start-Sleep -Milliseconds 200
    } while ($clock.Elapsed.TotalSeconds -lt $Seconds)
    throw "the focus is on '$now', not '$Id'"
}

function Wait-Gone([string] $Id, [int] $Seconds = 5) {
    $condition = New-Object Windows.Automation.PropertyCondition($A::AutomationIdProperty, $Id)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (-not $script:window.FindFirst($Scope::Descendants, $condition)) { return }
        Start-Sleep -Milliseconds 250
    } while ($clock.Elapsed.TotalSeconds -lt $Seconds)
    throw "'$Id' is still there"
}

function Invoke-Id([string] $Id) {
    (Find-Id $Id).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    Start-Sleep -Milliseconds 700
}

function Invoke-Button([string] $Name, [int] $Seconds = 10) {
    $condition = New-Object Windows.Automation.AndCondition(
        (New-Object Windows.Automation.PropertyCondition($A::NameProperty, $Name)),
        (New-Object Windows.Automation.PropertyCondition($A::ControlTypeProperty, [Windows.Automation.ControlType]::Button)))
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $button = $script:window.FindFirst($Scope::Descendants, $condition)
        if ($button) {
            $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
            Start-Sleep -Milliseconds 700
            return
        }
        Start-Sleep -Milliseconds 250
    } while ($clock.Elapsed.TotalSeconds -lt $Seconds)
    throw "no '$Name' button"
}

function Find-TextLike([string] $Id, [string] $Like, [int] $Seconds = 10) {
    $isText = New-Object Windows.Automation.PropertyCondition($A::ControlTypeProperty, [Windows.Automation.ControlType]::Text)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $root = Find-Id $Id $Seconds
        $found = @($root.FindAll($Scope::Descendants, $isText)) | Where-Object { $_.Current.Name -like $Like } | Select-Object -First 1
        if ($found) { return $found.Current.Name }
        Start-Sleep -Milliseconds 250
    } while ($clock.Elapsed.TotalSeconds -lt $Seconds)
    throw "nothing in '$Id' says '$Like'"
}

function Close-Window {
    $script:window.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).Close()
}

function Wait-Exit([int] $Seconds = 30) {
    if (-not $script:app.WaitForExit($Seconds * 1000)) { throw "Bookshelf didn't close within $Seconds s" }
    if ($script:app.ExitCode -ne 0) { throw "Bookshelf closed with exit code $($script:app.ExitCode)" }
}

function Writer-Timings {
    $t = @{}
    foreach ($pair in ((Find-Id 'WriterTiming').Current.Name -split ' ')) {
        $kv = $pair -split '='
        if ($kv.Count -eq 2) { $t[$kv[0]] = [double]::Parse($kv[1], [Globalization.CultureInfo]::InvariantCulture) }
    }
    return $t
}

function Status-Words {
    $status = Wait-Name 'WriterStatus' '*Saved'
    if ($status -notmatch '([\d,.\s]+) words?') { throw "no word count in '$status'" }
    return [int]($Matches[1] -replace '[^\d]', '')
}

function Caret-Offset {
    $page = (Find-Id 'Editor').Current.BoundingRectangle
    $rects = @()
    for ($try = 0; $try -lt 5 -and $rects.Count -eq 0; $try++) {
        try {
            $caret = (Editor-Pattern).GetSelection()[0].Clone()
            $caret.ExpandToEnclosingUnit([Windows.Automation.Text.TextUnit]::Character)
            $rects = @($caret.GetBoundingRectangles())
        }
        catch { Start-Sleep -Milliseconds 500 }
    }
    if ($rects.Count -eq 0) { throw 'the caret has no rectangle (is it off the page?)' }
    $middle = $rects[0].Top + $rects[0].Height / 2
    return ($middle - ($page.Top + $page.Height / 2)) / $page.Height
}

function Line-Rect([string] $Text) {
    $rects = @((Editor-Pattern).DocumentRange.FindText($Text, $false, $false).GetBoundingRectangles())
    if ($rects.Count -eq 0) { throw "'$Text' isn't on the page" }
    return $rects[0]
}

function Line-Room([string] $Text, [string] $Before) {
    $page = (Find-Id 'Editor').Current.BoundingRectangle
    $line = Line-Rect $Text
    $pitch = $line.Top - (Line-Rect $Before).Top
    if ($pitch -le 0) { throw "'$Before' isn't above '$Text'" }
    return @{ Above = ($line.Top - $page.Top) / $pitch; Below = ($page.Bottom - $line.Bottom) / $pitch; Pitch = $pitch }
}

function Wait-Room([scriptblock] $Ready) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 300
        $v = Look-Values
        if (& $Ready $v) { return $v }
    } while ($clock.Elapsed.TotalSeconds -lt 5)
    throw "the writer's look never said how much room the caret has: '$($v.raw)'"
}

function Look-Values {
    $raw = (Find-Id 'WriterLook').Current.Name
    $v = @{ raw = $raw }
    foreach ($pair in ($raw -split ' ')) {
        $kv = $pair -split '=', 2
        if ($kv.Count -eq 2) { $v[$kv[0]] = $kv[1] }
    }
    return $v
}

function Wait-Look([scriptblock] $Test, [string] $What, [int] $Seconds = 8) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $v = Look-Values
        if ($v.raw -and (& $Test $v)) { return $v }
        Start-Sleep -Milliseconds 250
    } while ($clock.Elapsed.TotalSeconds -lt $Seconds)
    throw "$What; the writer says '$($v.raw)'"
}

function Num([string] $Text) { [double]::Parse($Text, [Globalization.CultureInfo]::InvariantCulture) }

function Assert-FocusLook([string] $When) {
    Start-Sleep -Milliseconds 1200
    Wait-Look {
        param($v)
        $span = $v.bright -split '-'
        $v.focus -eq 'on' -and [int]$v.dimInBright -eq 0 -and [int]$v.litOutside -eq 0 -and [int]$span[1] -gt [int]$span[0]
    } "$When, the caret's sentence isn't the only one at full strength"
}

function Click-Id([string] $Id) {
    $r = (Find-Id $Id).Current.BoundingRectangle
    [Win]::SetForegroundWindow($script:hwnd) | Out-Null
    Start-Sleep -Milliseconds 150
    [RealInput]::Click([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2))
    [RealInput]::MoveTo([int]($r.X + $r.Width / 2), [int]($r.Y + 300))
    Start-Sleep -Milliseconds 700
}

function Lit-Pixels([switch] $Dark) {
    Start-Sleep -Milliseconds 800
    $r = (Find-Id 'Editor').Current.BoundingRectangle
    $ink = if ($Dark) { 255 } else { 26 }
    [Win]::CountNear([int]$r.X, [int]$r.Y, [int]$r.Width, [int]$r.Height, $ink, $ink, $ink, 45)
}

function Long-Text {
    $sb = New-Object System.Text.StringBuilder
    for ($n = 1; $n -le 165; $n++) {
        [void]$sb.AppendLine("## Hall $n")
        [void]$sb.AppendLine('The house is **endless**, and its halls hold *statues* of every kind. I walk them each morning and note down what the tides have done to the lower floors, and which birds have come back.')
        [void]$sb.AppendLine('- A list item with `code` in it, and ~~struck~~ words.')
        [void]$sb.AppendLine('> A quote that runs on for a while, so that this line wraps at least once in the column.')
        [void]$sb.AppendLine('')
    }
    return $sb.ToString()
}

function Open-Book([string] $Shelf, [string] $Title) {
    Keys $Shelf
    Start-Sleep -Milliseconds 500
    $item = Shelf-Cards | Where-Object { $_.Current.Name -like "$Title*" } | Select-Object -First 1
    if (-not $item) { throw "no '$Title' on the shelf" }
    $item.SetFocus()
    Keys '{ENTER}'
    Wait-Name 'BookTitle' $Title | Out-Null
}

function Open-Writer([string] $Shelf, [string] $Title) {
    Open-Book $Shelf $Title
    Keys '^e'
    Find-Id 'Editor' | Out-Null
    Wait-Name 'WriterStatus' '*Saved' | Out-Null
    Wait-Focused 'Editor'
}

$interactive = 'Button', 'CheckBox', 'ComboBox', 'Edit', 'Hyperlink', 'List', 'ListItem', 'MenuItem',
    'Pane', 'RadioButton', 'Slider', 'Spinner', 'SplitButton', 'TabItem', 'Tree', 'TreeItem'
function Check-Names([string] $Where) {
    $focusable = New-Object Windows.Automation.PropertyCondition($A::IsKeyboardFocusableProperty, $true)
    $nameless = @($script:window.FindAll($Scope::Descendants, $focusable) | ForEach-Object {
        $type = $_.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''
        if (($interactive -contains $type) -and -not ("$($_.Current.Name)".Trim())) {
            "$type '$($_.Current.AutomationId)' ($($_.Current.ClassName))"
        }
    })
    if ($nameless.Count) {
        Write-Host "FAIL  Names on $Where : $($nameless -join ', ')"
        $failures.Add("Names on $Where : no name for $($nameless -join ', ')")
    }
    else { Write-Host "ok    Names on $Where" }
}

Start-Bookshelf @('--demo-empty')
Step 'First run asks for a profile' {
    Wait-Name 'WelcomeHeading' 'Welcome' | Out-Null
    Find-Id 'NewProfileName' | Out-Null
    Snap '00-welcome'
    Check-Names 'the welcome page'
}
Stop-Bookshelf

Start-Bookshelf @('--demo-journal')

Step 'Reading shelf shows its books as cards' {
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    $items = Shelf-Cards
    if ($items.Count -lt 2) { throw "only $($items.Count) books on Reading" }
    Write-Host ("      " + (($items | ForEach-Object { $_.Current.Name }) -join ' | '))
    if (-not ($items | Where-Object { $_.Current.Name -like 'The Left Hand of Darkness*' })) { throw 'no Left Hand of Darkness' }
    $boxes = Card-Boxes
    $grid = (Find-Id 'ShelfList').Current.BoundingRectangle
    $middle = ($boxes[0].X + $boxes[1].X + $boxes[1].Width) / 2
    if ([Math]::Abs($middle - ($grid.X + $grid.Width / 2)) -gt 3) { throw "the row's middle is at $middle, the grid's at $($grid.X + $grid.Width / 2)" }
    Snap '01-reading'
    Check-Names 'a shelf'
}
Step 'The shelves are tabs, and a click opens one' {
    $tabs = Find-Id 'ShelfTabs'
    if ($tabs.Current.ControlType -ne [Windows.Automation.ControlType]::Tab) { throw "the shelves are a $($tabs.Current.ControlType.ProgrammaticName), not a tab list" }
    $reading = Find-Id 'ReadingShelf'
    if ($reading.Current.ControlType -ne [Windows.Automation.ControlType]::TabItem) { throw "Reading is a $($reading.Current.ControlType.ProgrammaticName), not a tab" }
    if (-not (Is-Selected 'ReadingShelf')) { throw 'Reading is not the selected tab' }
    if (Is-Selected 'FinishedShelf') { throw 'Finished is selected too' }
    Click-Id 'FinishedShelf'
    Wait-Name 'ShelfHeading' 'Finished' | Out-Null
    if (-not (Is-Selected 'FinishedShelf')) { throw 'Finished is not selected after clicking it' }
    Keys '^1'
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    if (-not (Is-Selected 'ReadingShelf')) { throw 'Ctrl+1 did not select Reading' }
}
Step 'Ctrl+2: Finished, by year' {
    Keys '^2'
    Wait-Name 'ShelfHeading' 'Finished' | Out-Null
    if ((Shelf-Cards).Count -lt 4) { throw 'fewer than 4 finished books' }
    Snap '02-finished'
}
Step 'Three to a row, all the same width, a short row in the middle' {
    Keys '^f'
    Keys 'e'
    Wait-Name 'ShelfCount' '4 matches' | Out-Null
    Wait-Cards 4
    $boxes = Card-Boxes
    $grid = (Find-Id 'ShelfList').Current.BoundingRectangle
    Write-Host ("      cards: " + (($boxes | ForEach-Object { "$([int]$_.X),$([int]$_.Y) $([int]$_.Width)x$([int]$_.Height)" }) -join ' | ') + "; grid $([int]$grid.X)..$([int]($grid.X + $grid.Width))")
    if ([Math]::Abs($boxes[0].Y - $boxes[2].Y) -gt 1 -or $boxes[3].Y -le $boxes[0].Y) { throw 'not three to a row' }
    if (@($boxes | Where-Object { [Math]::Abs($_.Width - $boxes[0].Width) -gt 1 }).Count) { throw 'the cards are not all the same width' }
    if ([Math]::Abs($boxes[0].X - $grid.X) -gt 2 -or [Math]::Abs($boxes[2].X + $boxes[2].Width - $grid.X - $grid.Width) -gt 2) { throw 'the full row does not fill the column' }
    if ([Math]::Abs($boxes[3].X + $boxes[3].Width / 2 - ($grid.X + $grid.Width / 2)) -gt 3) { throw 'the last row is not in the middle' }
    if ($grid.Width -gt 692) { throw "the column is $($grid.Width) wide, more than 688" }
    Snap '02b-grid-rows'
    Keys '{ESC}'
    Keys '{ESC}'
    Wait-Gone 'SearchBox'
}
Step 'Narrow windows: two to a row, then one, the tabs as icons' {
    $before = $script:window.Current.BoundingRectangle
    Resize-Window 620 $before.Height
    try {
        $boxes = Card-Boxes
        if ($boxes.Count -lt 2 -or [Math]::Abs($boxes[0].Y - $boxes[1].Y) -gt 1) { throw 'not two to a row' }
        if ($boxes.Count -ge 3 -and [Math]::Abs($boxes[0].Y - $boxes[2].Y) -le 1) { throw 'three to a row in a narrow window' }
        Snap '02c-finished-narrow'
        Check-Names 'a narrow window'
        Resize-Window 420 $before.Height
        $boxes = Card-Boxes
        if ($boxes.Count -ge 2 -and [Math]::Abs($boxes[0].Y - $boxes[1].Y) -le 1) { throw 'two to a row in a 420 px window' }
        Snap '02d-finished-one-column'
        Check-Names 'a very narrow window'
        Open-Book '^2' 'Dune'
        Snap '04b-book-narrow'
        Keys '%{LEFT}'
        Wait-Name 'ShelfHeading' 'Finished' | Out-Null
    }
    finally { Resize-Window $before.Width $before.Height }
}
Step 'Back from a book: the focus is on its card' {
    Open-Book '^2' 'A Wizard of Earthsea'
    Keys '%{LEFT}'
    Wait-Name 'ShelfHeading' 'Finished' | Out-Null
    Start-Sleep -Milliseconds 500
    $focused = [Windows.Automation.AutomationElement]::FocusedElement.Current
    if ($focused.AutomationId -ne 'BookCard' -or $focused.Name -notlike 'A Wizard of Earthsea*') { throw "the focus is on '$($focused.Name)' ($($focused.AutomationId))" }
}
Step 'Ctrl+3: Someday' {
    Keys '^3'
    Wait-Name 'ShelfHeading' 'Someday' | Out-Null
    Snap '03-someday'
}
Step 'An edited book: its card, its pills and what changed' {
    Keys '^1'
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    $card = Shelf-Cards | Where-Object { $_.Current.Name -like 'Piranesi*' } | Select-Object -First 1
    if (-not $card) { throw 'no Piranesi on Reading' }
    if ($card.Current.Name -notlike '*Multiple editors*') { throw "Piranesi's card says '$($card.Current.Name)'" }
    Open-Book '^1' 'Piranesi'
    Wait-Name 'BookChanged' 'Sam and you changed: publisher, pages, ISBN*' | Out-Null
    Wait-Name 'EditorsButton' 'Multiple editors*' | Out-Null
    Snap '04c-book-edited'
    Check-Names 'an edited book'
}
Step 'The edit history: newest first, then Esc closes it' {
    Invoke-Id 'EditorsButton'
    try {
        $lines = @(List-Items 'EditHistoryList' | ForEach-Object { $_.Current.Name })
        Write-Host ("      " + ($lines -join ' | '))
        if ($lines.Count -ne 2 -or $lines[0] -notlike 'Sam changed ISBN, *' -or $lines[1] -notlike 'You changed publisher, pages, *') { throw "the history says '$($lines -join ' | ')'" }
        Snap '04d-edit-history'
        Check-Names 'the edit history'
    }
    finally {
        Keys '{ESC}'
        Keys '%{LEFT}'
    }
    Wait-Gone 'EditHistoryList'
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
}
Step 'Open a book' {
    Keys '^2'
    Wait-Name 'ShelfHeading' 'Finished' | Out-Null
    $first = (Shelf-Cards)[0]
    $first.SetFocus()
    Keys '{ENTER}'
    Wait-Name 'BookTitle' 'Dune' | Out-Null
    Snap '04-book'
    Check-Names "a book's page"
}
Step 'Ctrl+R: read' {
    Keys '^r'
    Find-Id 'ReaderText' | Out-Null
    Snap '05-reader'
    $name = (Find-Id 'FullScreenButton').Current.Name
    if ($name -ne 'Full screen (F11 or Ctrl+Shift+Enter)') { throw "the full screen button says '$name'" }
    Check-Names 'the reading page'
}
Step 'F11 or Ctrl+Shift+Enter: full screen, Esc to leave' {
    Keys '{F11}'
    Wait-Gone 'SettingsButton'
    Start-Sleep -Seconds 1
    Snap '06-reader-full-screen'
    Keys '{ESC}'
    Find-Id 'SettingsButton' 5 | Out-Null
    Keys '^+{ENTER}'
    Wait-Gone 'SettingsButton'
    Keys '{ESC}'
    Find-Id 'SettingsButton' 5 | Out-Null
}
Step 'Alt+Left, then Ctrl+E: write' {
    Keys '%{LEFT}'
    Wait-Name 'BookTitle' 'Dune' | Out-Null
    Keys '^e'
    Find-Id 'Editor' | Out-Null
    Wait-Name 'WriterStatus' '*Saved' | Out-Null
    Wait-Focused 'Editor'
    Keys '^{HOME}'
    Snap '07-writer'
    Check-Names 'the writing page'
}
Step 'Typing saves by itself' {
    $before = (Find-Id 'WriterStatus').Current.Name
    Keys '^{END}{ENTER}{ENTER}Written by the UI tour.'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $now = (Find-Id 'WriterStatus').Current.Name
        if ($now -like '*Saved' -and $now -ne $before) { break }
        Start-Sleep -Milliseconds 250
    } while ($clock.Elapsed.TotalSeconds -lt 10)
    if ($now -eq $before -or $now -notlike '*Saved') { throw "the status went from '$before' to '$now'" }
    Write-Host "      $before -> $now"
    Snap '08-writer-saved'
    Keys '%{LEFT}'
    Wait-Name 'BookTitle' 'Dune' | Out-Null
    $preview = (Find-Id 'SummaryPreview')
    $text = $preview.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern).DocumentRange.GetText(-1)
    if ($text -notlike '*Written by the UI tour.*') { throw "the book page doesn't show the new text" }
}
Step 'Ctrl+, : settings' {
    Keys '^,'
    Find-Id 'SettingsScroller' | Out-Null
    Snap '09-settings'
    Check-Names 'Settings'
    $scroll = (Find-Id 'SettingsScroller').GetCurrentPattern([Windows.Automation.ScrollPattern]::Pattern)
    $scroll.SetScrollPercent(-1, 45)
    Snap '10-settings-middle'
    $scroll.SetScrollPercent(-1, 100)
    Snap '11-settings-end'
}
Step 'F1: the manual' {
    Keys '{F1}'
    Find-Id 'ManualContents' | Out-Null
    Find-Id 'getting-started' | Out-Null
    Snap '12-manual'
    Check-Names 'the manual'
    $item = List-Items 'ManualContents' | Where-Object { $_.Current.Name -eq 'Full screen' } | Select-Object -First 1
    if (-not $item) { throw 'no Full screen in the contents' }
    $item.SetFocus()
    Keys '{ENTER}'
    $section = (Find-Id 'full-screen').GetCurrentPattern([Windows.Automation.TextPattern]::Pattern).DocumentRange.GetText(-1)
    if ($section -notlike '*F11*Ctrl+Shift+Enter*') { throw "the manual's Full screen section says '$section'" }
    Snap '12b-manual-full-screen'
}
Step 'Ctrl+?: shortcuts' {
    Keys '^?'
    $condition = New-Object Windows.Automation.PropertyCondition($A::NameProperty, 'Keyboard shortcuts')
    Start-Sleep -Seconds 1
    if (-not $script:window.FindFirst($Scope::Descendants, $condition)) { throw 'no Keyboard shortcuts dialog' }
    Snap '13-shortcuts'
    Check-Names 'the shortcuts list'
    (Find-Id 'ShortcutsList').GetCurrentPattern([Windows.Automation.ScrollPattern]::Pattern).SetScrollPercent(-1, 100)
    Snap '13b-shortcuts-end'
    Keys '{ESC}'
}
Step 'Ctrl+N: add a book' {
    Keys '^1'
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    Keys '^n'
    Find-Id 'BookSearch' | Out-Null
    Snap '14-add-book'
    Check-Names 'Add a book'
    Keys 'le guin'
    $deadline = (Get-Date).AddSeconds(10)
    while ((List-Items 'SearchResults').Count -lt 4) {
        if ((Get-Date) -gt $deadline) { throw 'no search results' }
        Start-Sleep -Milliseconds 250
    }
    Start-Sleep -Seconds 1
    Snap '14b-add-book-results'
    Check-Names 'Add a book, with results'
    Click-Id 'AdvancedSearch'
    Find-Id 'EveryTimeSources' | Out-Null
    Snap '14c-add-book-advanced'
    Check-Names 'Advanced search'
    Keys '{ESC}'
}
Step 'Delete, then Undo' {
    $before = (Shelf-Cards).Count
    (Shelf-Cards)[0].SetFocus()
    Keys '{ENTER}'
    Find-Id 'BookTitle' | Out-Null
    Keys '{DELETE}'
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    Start-Sleep -Seconds 1
    $after = (Shelf-Cards).Count
    if ($after -ne $before - 1) { throw "$before books before removing, $after after" }
    Snap '15-removed-undo'
    Keys '^z'
    Start-Sleep -Seconds 1
    $restored = (Shelf-Cards).Count
    if ($restored -ne $before) { throw "$restored books after Undo, not $before" }
}
Step 'Type to search' {
    Keys '^2'
    Wait-Name 'ShelfHeading' 'Finished' | Out-Null
    Keys '^f'
    Keys 'earthsea'
    Wait-Name 'ShelfCount' '1 match' | Out-Null
    Wait-Cards 1
    Snap '16-search'
    Keys '{ESC}'
    Keys '{ESC}'
    Wait-Gone 'SearchBox'
}
Step 'Back from a shelf: the profiles' {
    Keys '%{LEFT}'
    Wait-Name 'WelcomeHeading' "Who's reading?" | Out-Null
    $rows = Find-Id 'ProfilesList'
    $isButton = New-Object Windows.Automation.PropertyCondition($A::ControlTypeProperty, [Windows.Automation.ControlType]::Button)
    $names = @($rows.FindAll($Scope::Descendants, $isButton) | ForEach-Object { $_.Current.Name })
    Write-Host ("      profiles: " + ($names -join ' | '))
    if (($names -join ',') -ne 'Avery,Jo,Sam') { throw "the profiles are '$($names -join ', ')'" }
    Find-Id 'NewProfileName' | Out-Null
    Wait-Gone 'ShelfTabs'
    Snap '17-profiles'
    Check-Names 'the profiles page'
    $avery = $rows.FindFirst($Scope::Descendants, (New-Object Windows.Automation.PropertyCondition($A::NameProperty, 'Avery')))
    $r = $avery.Current.BoundingRectangle
    [Win]::SetForegroundWindow($script:hwnd) | Out-Null
    [RealInput]::Click([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2))
    [RealInput]::MoveTo([int]($r.X + $r.Width / 2), [int]($r.Y + 300))
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    if (-not (Is-Selected 'ReadingShelf')) { throw 'Reading is not selected' }
}
Stop-Bookshelf

Start-Bookshelf @('--demo-journal')

Step 'Writer: Markdown is highlighted as you type' {
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    Open-Writer '^2' 'Dune'
    Keys '^{END}{ENTER}{ENTER}A **bold** move.'
    Wait-EditorEnd 'A **bold** move.' | Out-Null
    $doc = (Editor-Pattern).DocumentRange
    $word = $doc.FindText('bold', $true, $false)
    $weight = $word.GetAttributeValue([Windows.Automation.TextPattern]::FontWeightAttribute)
    if ([int]$weight -lt 600) { throw "'bold' has weight $weight" }
    $plain = $doc.FindText('move', $true, $false)
    $plainWeight = $plain.GetAttributeValue([Windows.Automation.TextPattern]::FontWeightAttribute)
    if ([int]$plainWeight -ge 600) { throw "'move' is bold too ($plainWeight)" }
    $marked = $doc.FindText('**bold**', $true, $false)
    $color = $marked.GetAttributeValue([Windows.Automation.TextPattern]::ForegroundColorAttribute)
    if ($color -ne [Windows.Automation.TextPattern]::MixedAttributeValue) { throw "'**bold**' is all one color ($color)" }
    $quote = $doc.FindText('Big ideas', $true, $false)
    if (-not $quote.GetAttributeValue([Windows.Automation.TextPattern]::IsItalicAttribute)) { throw 'the quote is not italic' }
    $fonts = @($word, $plain, $quote) | ForEach-Object { $_.GetAttributeValue([Windows.Automation.TextPattern]::FontNameAttribute) }
    if (@($fonts | Select-Object -Unique).Count -ne 1 -or $fonts[0] -notlike '*iA Writer Duo*') { throw "fonts: $($fonts -join ', ')" }
    Write-Host "      'bold' weight $weight, 'move' $plainWeight; '**bold**' has mixed colors; all in $($fonts[0])"
    Snap '40-writer-typed-markdown'
}
Step 'Writer: Ctrl+B, Ctrl+I and Ctrl+K on a word, each taken back by one Ctrl+Z' {
    Keys '{ENTER}plain'
    $before = Wait-EditorEnd "move.`nplain"
    foreach ($case in @(@('^b', '**plain**'), @('^i', '*plain*'), @('^k', '[plain]()'))) {
        $key, $marked = $case
        Keys $key
        $after = Wait-EditorEnd "`n$marked"
        if ($after.Length -ne $before.Length + $marked.Length - 'plain'.Length) {
            throw "$key added $($after.Length - $before.Length) characters, not $($marked.Length - 'plain'.Length)"
        }
        Keys '^z'
        $undone = Wait-EditorEnd "move.`nplain"
        if ($undone -ne $before) { throw "one Ctrl+Z after $key didn't bring back the text as it was" }
        Write-Host "      $key -> '$marked', Ctrl+Z -> 'plain'"
    }
    [Win]::SetForegroundWindow($script:hwnd) | Out-Null
    [RealInput]::PressHeld([uint16[]]@([RealInput]::Control), 0x42, 900)
    Wait-EditorEnd "`n**plain**" | Out-Null
    Keys '^z'
    Wait-EditorEnd "move.`nplain" | Out-Null
    Keys '^b'
    Wait-EditorEnd "`n**plain**" | Out-Null
    Keys '^z'
    Wait-EditorEnd "move.`nplain" | Out-Null
    Keys '^y'
    Wait-EditorEnd "`n**plain**" | Out-Null
    Invoke-Id 'FormatItalic'
    Wait-EditorEnd "`n***plain***" | Out-Null
    Keys '^z'
    Wait-EditorEnd "`n**plain**" | Out-Null
    Wait-Focused 'Editor'
}
Step 'Writer: headings are bigger by level' {
    Keys '^{HOME}{END}{ENTER}{ENTER}## A second level{ENTER}{ENTER}### And a third'
    $v = Wait-Look { param($v) $v.h1 -and $v.h2 -and $v.h3 -and $v.body } 'not every heading level has a size'
    $h1, $h2, $h3, $body = (Num $v.h1), (Num $v.h2), (Num $v.h3), (Num $v.body)
    Write-Host "      text sizes (points): h1 $h1, h2 $h2, h3 $h3, body $body"
    if (-not ($h1 -gt $h2 -and $h2 -gt $h3 -and $h3 -gt $body)) { throw "sizes h1 $h1, h2 $h2, h3 $h3, body ${body}: not bigger by level" }
    Keys '^{HOME}'
    Snap '40b-writer-headings'
}
Step 'Writer: focus mode dims all but the caret''s sentence, and follows the caret' {
    Keys '^{HOME}{DOWN 6}{END}'
    $all = Lit-Pixels
    Keys '^+f'
    $toggle = (Find-Id 'FocusModeButton').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
    if ($toggle.Current.ToggleState -ne [Windows.Automation.ToggleState]::On) { throw 'Ctrl+Shift+F: Focus is not pressed' }
    $first = Assert-FocusLook 'Focus mode on (Ctrl+Shift+F)'
    $focused = Lit-Pixels
    Write-Host "      bright $($first.bright); ink pixels: $all before, $focused in focus mode"
    if ($focused -lt 150) { throw "only $focused pixels of text at full strength in focus mode" }
    Snap '44a-writer-focus'
    Keys 'x'
    Assert-FocusLook 'After typing a letter' | Out-Null
    Keys '{BACKSPACE}'
    Keys '^{HOME}'
    $moved = Assert-FocusLook 'After moving the caret to the top'
    if ($moved.bright -eq $first.bright) { throw "the bright sentence stayed at $($first.bright) when the caret moved" }
    Write-Host "      the caret moved up: bright $($first.bright) -> $($moved.bright)"
    Keys '{DOWN 6}{END}'
    Assert-FocusLook 'After moving back' | Out-Null
    Keys ' Then more words.'
    Assert-FocusLook 'After typing words' | Out-Null
    Keys '^{DOWN}{LEFT} And one more. '
    Assert-FocusLook 'After finishing a sentence at the end of a line' | Out-Null
    $page = (Find-Id 'Editor').Current.BoundingRectangle
    [RealInput]::MoveTo([int]($page.X + $page.Width / 2), [int]($page.Y + $page.Height / 2))
    Start-Sleep -Seconds 2
    [RealInput]::MoveTo([int]($page.X - 120), [int]($page.Y + $page.Height / 2))
    Start-Sleep -Seconds 1
    Assert-FocusLook 'After the pointer went over the text and away' | Out-Null
    Keys '^f'
    Start-Sleep -Seconds 1
    Assert-FocusLook 'With the search box focused' | Out-Null
    Keys '{ESC}'
    (Find-Id 'Editor').SetFocus()
    Wait-Focused 'Editor'
    Assert-FocusLook 'Back in the text' | Out-Null
    $other = Start-Process notepad.exe -PassThru
    try {
        Start-Sleep -Seconds 2
        Assert-FocusLook 'With another window in front' | Out-Null
    }
    finally {
        Stop-Process -Id $other.Id -Force -ErrorAction SilentlyContinue
        [Win]::SetForegroundWindow($script:hwnd) | Out-Null
    }
    Start-Sleep -Seconds 1
    Wait-Focused 'Editor'
    Assert-FocusLook 'Back from the other window' | Out-Null
    $focused = Lit-Pixels
    Keys '^+f'
    Wait-Look { param($v) $v.focus -eq 'off' -and [int]$v.dimmed -eq 0 } 'Focus mode off (Ctrl+Shift+F), some text is still dimmed' 3 | Out-Null
    $after = Lit-Pixels
    Write-Host "      ink pixels: $focused in focus mode, $after after"
    if ($after -lt $focused * 1.5) { throw "turning focus mode off left the text dimmed on screen ($focused ink pixels in focus mode, $after after)" }
    Click-Id 'FocusModeButton'
    Assert-FocusLook 'Focus mode on (the button)' | Out-Null
    Click-Id 'FocusModeButton'
    Wait-Look { param($v) $v.focus -eq 'off' -and [int]$v.dimmed -eq 0 } 'Focus mode off (the button), some text is still dimmed' 3 | Out-Null
    Wait-Focused 'Editor'
}
Step 'Writer: full screen with F11 or Ctrl+Shift+Enter, and Esc' {
    $keys = (Find-Id 'WriterFullScreenButton').Current.AcceleratorKey
    $name = (Find-Id 'WriterFullScreenButton').Current.Name
    Write-Host "      the button: '$name', keys '$keys'"
    if ($keys -ne 'F11 or Ctrl+Shift+Enter') { throw "the full screen button's keys are '$keys'" }
    $text = Editor-Text
    Keys '{F11}'
    Wait-Gone 'SettingsButton'
    Keys '{ESC}'
    Find-Id 'SettingsButton' | Out-Null
    Keys '^+{ENTER}'
    Wait-Gone 'SettingsButton'
    Keys '^+{ENTER}'
    Find-Id 'SettingsButton' 5 | Out-Null
    Keys '^+{ENTER}'
    Wait-Gone 'SettingsButton'
    Keys '{ESC}'
    Find-Id 'SettingsButton' 5 | Out-Null
    if ((Editor-Text) -ne $text) { throw 'the full screen keys changed the text' }
    Wait-Focused 'Editor'
}
Step 'Writer: the formatting bar from the keyboard' {
    Keys '+{TAB}'
    Wait-Focused 'FormatBold'
    Keys '{RIGHT}'
    Wait-Focused 'FormatItalic'
    $tip = (Find-Id 'FormatBold').Current.HelpText
    $key = (Find-Id 'FormatBold').Current.AcceleratorKey
    if ($key -ne 'Ctrl+B') { throw "Bold's key is '$key'" }
    $names = @('FormatBold', 'FormatItalic', 'FormatStrike', 'FormatCode', 'FormatHeading1', 'FormatHeading2', 'FormatHeading3',
        'FormatQuote', 'FormatBullets', 'FormatNumbered', 'FormatLink', 'FocusModeButton', 'WriterFullScreenButton') |
        ForEach-Object { (Find-Id $_).Current.Name }
    Write-Host ("      bar: " + ($names -join ' | '))
    Snap '41-writer-format-bar'
    Keys '{ESC}'
    Wait-Focused 'Editor'
}
Step 'Writer: the changes save by themselves' {
    $words = Status-Words
    Keys '%{LEFT}'
    Wait-Name 'BookTitle' 'Dune' | Out-Null
    $preview = (Find-Id 'SummaryPreview')
    $text = $preview.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern).DocumentRange.GetText(-1)
    if ($text -notlike '*A bold move.*') { throw "the book page doesn't show the new text" }
    Write-Host "      $words words saved"
}
Step 'Writer: lists carry on with Enter, nest with Tab, un-nest with Shift+Tab, each undone by one Ctrl+Z' {
    Open-Writer '^2' 'Middlemarch'
    Keys '^{END}{ENTER}'
    Wait-EditorEnd "perfect.`n4." | Out-Null
    Keys 'Its letters{ENTER}'
    Wait-EditorEnd "`n4. Its letters`n5." | Out-Null
    Keys '{TAB}'
    Wait-EditorEnd "letters`n   5." | Out-Null
    Wait-Focused 'Editor'
    Keys '+{TAB}'
    Wait-EditorEnd "letters`n5." | Out-Null
    Wait-Focused 'Editor'
    Keys '^z'
    Wait-EditorEnd "letters`n   5." | Out-Null
    Keys '^z'
    Wait-EditorEnd "letters`n5." | Out-Null
    Keys '^z'
    $undone = Wait-EditorEnd "`n4. Its letters"
    if ($undone -match '5\.') { throw 'one Ctrl+Z after Enter left the new item' }
    Write-Host '      Enter -> 5., Tab -> nested, Shift+Tab -> back; Ctrl+Z took back each'
    Keys '{ENTER}{ENTER}after'
    Wait-EditorEnd "Its letters`n`nafter" | Out-Null
    $font = (Editor-Pattern).DocumentRange.FindText('after', $true, $false).GetAttributeValue([Windows.Automation.TextPattern]::FontNameAttribute)
    if ("$font" -notlike '*iA Writer Duo*') { throw "the text typed after the list is in '$font'" }
    Keys '^z'
    Keys '^z'
    Wait-EditorEnd "letters`n5." | Out-Null
    Keys '{ENTER}- apples{ENTER}'
    Wait-EditorEnd "`n`n- apples`n-" | Out-Null
    Snap '41a-writer-lists'
    Keys '^z'
    Wait-EditorEnd "`n`n- apples" | Out-Null
    Keys '+{ENTER}'
    Start-Sleep -Milliseconds 300
    $raw = (Editor-Pattern).DocumentRange.GetText(-1)
    if ($raw.Contains([char]0x0B)) { throw 'Shift+Enter put a soft break (U+000B) in the text' }
    $tail = $raw.Substring([Math]::Max(0, $raw.Length - 10))
    Write-Host ("      Shift+Enter after '- apples': ...{0}" -f (($tail.ToCharArray() | ForEach-Object { 'U+{0:X4}' -f [int]$_ }) -join ' '))
    if ($raw -match "apples\s+- ") { throw 'Shift+Enter started a new item' }
    Keys '{BACKSPACE}'
    Wait-EditorEnd "`n`n- apples" | Out-Null
}
Step 'Writer: the caret keeps a few lines clear of the bottom and the top' {
    Wait-Focused 'Editor'
    Keys '^{END}{ENTER}{ENTER}'
    Keys ((1..30 | ForEach-Object { 'row{0:D2}{{ENTER}}' -f $_ }) -join '')
    Keys 'the end'
    Wait-EditorEnd "row30`nthe end" | Out-Null
    $room = Wait-Room { param($v) $v.ContainsKey('roomBelow') }
    Write-Host ("      at the end: {0} lines below the caret's line, {1} above" -f $room.roomBelow, $room.roomAbove)
    if ([double]$room.roomBelow -lt 2) { throw ("only {0} lines below the caret's line" -f $room.roomBelow) }
    Snap '41b-writer-caret-room'
    Keys '{UP 25}'
    $room = Wait-Room { param($v) $v.ContainsKey('roomAbove') -and [double]$v.roomBelow -gt 5 }
    Write-Host ("      25 lines up: {0} lines above the caret's line" -f $room.roomAbove)
    if ([double]$room.roomAbove -lt 2) { throw ("only {0} lines above the caret's line" -f $room.roomAbove) }
    Keys '%{LEFT}'
    Wait-Name 'BookTitle' 'Middlemarch' | Out-Null
}
Step 'Writer: prompts on an empty page' {
    Open-Writer '^1' 'Piranesi'
    $prompt = Wait-Name 'WriterPrompt' 'Where are you in the story?*'
    Write-Host ("      " + ($prompt -replace "`r?`n", ' / '))
    Snap '42-writer-prompts'
    Keys 'x'
    Wait-Gone 'WriterPrompt'
    Keys '{BACKSPACE}'
    Wait-Name 'WriterPrompt' 'Where are you*' | Out-Null
}
Step 'Writer: 10,000 words, typing in the middle stays fast' {
    Set-Clipboard -Value (Long-Text)
    Keys '^v'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 500
        $words = try { Status-Words } catch { 0 }
    } while ($words -lt 10000 -and $clock.Elapsed.TotalSeconds -lt 60)
    if ($words -lt 10000) {
        $log = Join-Path $env:LOCALAPPDATA "$WindowTitle\logs\startup.log"
        if (Test-Path $log) {
            Select-String -Path $log -Pattern 'Keys: Ctrl\+V|a paste reached' | Select-Object -Last 6 | ForEach-Object { Write-Host "      $($_.Line.Trim())" }
        }
        Write-Host ("      the clipboard here: " + ((Get-Clipboard -Raw) -as [string]).Length + " characters")
        throw "only $words words after pasting"
    }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 500
        $pasted = Writer-Timings
    } while ($pasted.background -eq 0 -and $clock.Elapsed.TotalSeconds -lt 30)
    Keys '%{LEFT}'
    Wait-Name 'BookTitle' 'Piranesi' | Out-Null
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Keys '^e'
    Find-Id 'Editor' | Out-Null
    Wait-Name 'WriterStatus' '*Saved' | Out-Null
    Wait-Focused 'Editor'
    $opened = $clock.Elapsed.TotalSeconds
    Keys '^{HOME}{DOWN 500}{END}'
    [Win]::SetForegroundWindow($script:hwnd) | Out-Null
    foreach ($c in ' Typed in the middle one key at a time'.ToCharArray()) {
        [RealInput]::Send([string]$c)
        Start-Sleep -Milliseconds 60
    }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 500
        $t = Writer-Timings
    } while (($t.edits -lt 30 -or $t.background -eq 0) -and $clock.Elapsed.TotalSeconds -lt 30)
    $text = Editor-Text
    $at = $text.IndexOf('Typed in the middle one key at a time')
    if ($at -lt $text.Length / 5 -or $at -gt $text.Length * 4 / 5) { throw "the typing landed at $at of $($text.Length)" }
    $line = ("Writer speed on {0:N0} words: {1} keys typed in the middle, median {2:F2} ms, 90% under {3:F2} ms, slowest {4:F2} ms. " +
        "Opening it: {5:N1} s to the page, {6} lines around the caret restyled in {7:F0} ms, the rest in {8:F0} ms while idle. " +
        "The paste: {9} lines in {10:F0} ms, the rest in {11:F0} ms while idle.") -f `
        $words, $t.edits, $t.median, $t.p90, $t.max, $opened, $t.bulkLines, $t.bulk, $t.background, $pasted.bulkLines, $pasted.bulk, $pasted.background
    Write-Host "      $line"
    Add-Content (Join-Path $Out 'writer-speed.txt') $line
    if ($t.edits -lt 30) { throw "only $($t.edits) keys were timed" }
    if ($t.median -gt 25 -or $t.p90 -gt 50) { throw "typing got slow: $line" }
    if ($t.bulk -gt 2000) { throw "opening got slow: $line" }
    Snap '43-writer-long'
}
Step 'Writer: focus mode keeps the line mid-page' {
    Keys '^+f'
    $toggle = (Find-Id 'FocusModeButton').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
    if ($toggle.Current.ToggleState -ne [Windows.Automation.ToggleState]::On) { throw 'Focus is not pressed' }
    Keys '{DOWN 12}'
    Start-Sleep -Seconds 1
    Keys '{DOWN 12}'
    Start-Sleep -Seconds 1
    $offset = Caret-Offset
    Write-Host ("      the caret's line is {0:P0} of the page from its middle" -f $offset)
    if ([Math]::Abs($offset) -gt 0.15) { throw ("the caret's line is {0:P0} from the middle" -f $offset) }
    Snap '44-writer-focus'
}
Step 'Writer: F11 full screen, Esc to leave' {
    Keys '{F11}'
    Wait-Gone 'SettingsButton'
    Start-Sleep -Seconds 1
    Snap '45-writer-full-screen'
    Keys '{ESC}'
    Find-Id 'SettingsButton' | Out-Null
    Keys '^+f'
    $toggle = (Find-Id 'FocusModeButton').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
    if ($toggle.Current.ToggleState -ne [Windows.Automation.ToggleState]::Off) { throw 'Focus is still pressed' }
}
Stop-Bookshelf

$kept = Join-Path $env:RUNNER_TEMP 'demo-journal-kept'
Start-Bookshelf @('--demo-journal-in', "`"$kept`"")
Step 'Writer: closing the window saves what was just typed' {
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    Open-Writer '^2' 'Dune'
    Type-Now '^{END}{ENTER}Saved as the window closed.'
    Close-Window
    Wait-Exit
}
Start-Bookshelf @('--demo-journal-in', "`"$kept`"")
Step 'Writer: ...and it is there after starting again' {
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    Open-Book '^2' 'Dune'
    $preview = (Find-Id 'SummaryPreview')
    $text = $preview.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern).DocumentRange.GetText(-1)
    if ($text -notlike '*Saved as the window closed.*') { throw "the text typed before closing is gone" }
}
Stop-Bookshelf

Start-Bookshelf @('--demo-journal', '--demo-save-fails')
Step 'Writer: a failed save says so' {
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    Open-Writer '^2' 'Dune'
    Keys '^{END}{ENTER}These words will need rescuing.'
    $problem = Wait-Name 'WriterProblem' 'Not saved:*'
    Write-Host "      $problem"
    Snap '46-writer-not-saved'
}
Step 'Writer: leaving rescues the text to a file' {
    Keys '%{LEFT}'
    Wait-Name 'BookTitle' 'Dune' | Out-Null
    $notice = Find-TextLike 'Notice' "*couldn't be saved*"
    if ($notice -notmatch 'A copy of your text is in (.+?\.md)\.') { throw "no file in '$notice'" }
    $file = $Matches[1]
    if (-not (Test-Path -LiteralPath $file)) { throw "$file isn't there" }
    if ((Get-Content -LiteralPath $file -Raw) -notlike '*These words will need rescuing.*') { throw "$file doesn't hold the text" }
    Write-Host "      rescued to $file"
    Snap '47-writer-rescue-notice'
}
Step 'Writer: closing asks, after rescuing the text' {
    Keys '^e'
    Find-Id 'Editor' | Out-Null
    Wait-Focused 'Editor'
    Keys '^{END}{ENTER}And these too.'
    Wait-Name 'WriterProblem' 'Not saved:*' | Out-Null
    Close-Window
    $message = (Find-Id 'RescueMessage').Current.Name
    if ($message -notmatch 'A copy of your text is in (.+?\.md)\.') { throw "no file in '$message'" }
    $file = $Matches[1]
    if (-not (Test-Path -LiteralPath $file)) { throw "$file isn't there" }
    if ((Get-Content -LiteralPath $file -Raw) -notlike '*And these too.*') { throw "$file doesn't hold the text" }
    Write-Host "      rescued to $file"
    Snap '48-writer-rescue-dialog'
    Invoke-Button 'Keep Open'
    Start-Sleep -Seconds 1
    if ($script:app.HasExited) { throw 'Keep Open closed the window' }
    Close-Window
    Find-Id 'RescueMessage' | Out-Null
    Invoke-Button 'Close Anyway'
    Wait-Exit
}
Stop-Bookshelf

Start-Bookshelf @('--demo-journal', '--demo-profile', 'Sam')
Step 'Dark theme' {
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    Wait-Cards 1
    Snap '20-dark-reading'
    Keys '^2'
    Wait-Name 'ShelfHeading' 'Finished' | Out-Null
    Snap '21-dark-finished'
    (Shelf-Cards)[0].SetFocus()
    Keys '{ENTER}'
    Find-Id 'BookTitle' | Out-Null
    Snap '22-dark-book'
    Keys '^,'
    Find-Id 'SettingsScroller' | Out-Null
    Snap '23-dark-settings'
    Keys '^f'
    Keys 'dune'
    Wait-Name 'ShelfCount' '1 match' | Out-Null
    Snap '24-dark-search'
    Keys '{ESC}'
    Keys '{ESC}'
}
Step 'Dark writer: Markdown, focus mode, full screen' {
    Open-Writer '^1' 'To the Lighthouse'
    Keys '^{HOME}{END}{ENTER}{ENTER}## Part two{ENTER}{ENTER}### Time passes'
    $v = Wait-Look { param($v) $v.h1 -and $v.h2 -and $v.h3 } 'not every heading level has a size'
    if (-not ((Num $v.h1) -gt (Num $v.h2) -and (Num $v.h2) -gt (Num $v.h3) -and (Num $v.h3) -gt (Num $v.body))) { throw "heading sizes: $($v.raw)" }
    Keys '^{HOME}'
    Snap '50-dark-writer'
    Keys '{DOWN 7}^+f'
    Assert-FocusLook 'Dark, focus mode on' | Out-Null
    $focused = Lit-Pixels -Dark
    Snap '51-dark-writer-focus'
    Keys '{F11}'
    Wait-Gone 'SettingsButton'
    Start-Sleep -Seconds 1
    Snap '53-dark-writer-full-screen'
    Keys '{ESC}'
    Find-Id 'SettingsButton' 5 | Out-Null
    Keys '^+f'
    Wait-Look { param($v) $v.focus -eq 'off' -and [int]$v.dimmed -eq 0 } 'Dark, focus mode off, some text is still dimmed' 3 | Out-Null
    $after = Lit-Pixels -Dark
    Write-Host "      dark ink pixels: $focused in focus mode, $after after"
    if ($after -lt $focused * 1.5) { throw "turning focus mode off left the text dimmed on screen ($focused ink pixels in focus mode, $after after)" }
}
Step 'Dark writer: prompts on an empty page' {
    Keys '%{LEFT}'
    Find-Id 'BookTitle' | Out-Null
    Open-Writer '^3' 'Piranesi'
    Wait-Name 'WriterPrompt' 'Why do you want to read this one?*' | Out-Null
    Snap '52-dark-writer-prompts'
}
Step 'Dark writer: starting in focus mode, and the mouse' {
    Keys '^,'
    Find-Id 'SettingsScroller' | Out-Null
    $named = New-Object Windows.Automation.PropertyCondition($A::NameProperty, 'Start in focus mode')
    $switch = @($script:window.FindAll($Scope::Descendants, $named)) |
        Where-Object { $_.GetCurrentPropertyValue($A::IsTogglePatternAvailableProperty) } | Select-Object -First 1
    if (-not $switch) { throw "no 'Start in focus mode' switch" }
    $switch.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
    Start-Sleep -Seconds 1
    Open-Writer '^1' 'To the Lighthouse'
    $opened = Assert-FocusLook 'Opened in focus mode'
    $toggle = (Find-Id 'FocusModeButton').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
    if ($toggle.Current.ToggleState -ne [Windows.Automation.ToggleState]::On) { throw 'Focus is not pressed' }
    $word = (Editor-Pattern).DocumentRange.FindText('Mrs Ramsay', $false, $false)
    $rects = @($word.GetBoundingRectangles())
    if ($rects.Count -eq 0) { throw "'Mrs Ramsay' isn't on the screen" }
    [Win]::SetForegroundWindow($script:hwnd) | Out-Null
    [RealInput]::Click([int]($rects[0].X + 20), [int]($rects[0].Y + $rects[0].Height / 2))
    $clicked = Assert-FocusLook 'After clicking into a list item'
    if ($clicked.bright -eq $opened.bright) { throw "the bright sentence stayed at $($opened.bright) after the click" }
    Write-Host "      opened with $($opened.bright) bright; after the click $($clicked.bright)"
    Snap '54-dark-writer-focus-clicked'
    $focused = Lit-Pixels -Dark
    Click-Id 'FocusModeButton'
    Wait-Look { param($v) $v.focus -eq 'off' -and [int]$v.dimmed -eq 0 } 'Focus mode off (the button), some text is still dimmed' 3 | Out-Null
    $after = Lit-Pixels -Dark
    Write-Host "      dark ink pixels: $focused in focus mode, $after after"
    if ($after -lt $focused * 1.5) { throw "turning focus mode off left the text dimmed on screen ($focused ink pixels in focus mode, $after after)" }
}
Stop-Bookshelf

Start-Bookshelf @('--demo-journal', '--demo-profile', 'Jo')
Step 'Empty shelf' {
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    Find-Id 'EmptyAddBookButton' | Out-Null
    Snap '30-empty-shelf'
    Check-Names 'an empty shelf'
}
Stop-Bookshelf

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

public static class Contrast
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct HIGHCONTRAST { public int cbSize; public int dwFlags; public IntPtr lpszDefaultScheme; }

    [DllImport("user32.dll", SetLastError = true)]
    static extern bool SystemParametersInfo(uint action, uint param, ref HIGHCONTRAST value, uint flags);

    public static bool Set(bool on)
    {
        var hc = new HIGHCONTRAST { cbSize = Marshal.SizeOf(typeof(HIGHCONTRAST)), dwFlags = on ? 1 : 0 };
        return SystemParametersInfo(0x0043, (uint)hc.cbSize, ref hc, 0x2);
    }
}
"@
try {
    if (-not [Contrast]::Set($true)) { throw 'SystemParametersInfo refused' }
    Start-Sleep -Seconds 3
    Start-Bookshelf @('--demo-journal')
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    Snap '62-high-contrast-reading'
    Keys '^2'
    Wait-Name 'ShelfHeading' 'Finished' | Out-Null
    Snap '63-high-contrast-finished'
    Open-Book '^2' 'Dune'
    Snap '64-high-contrast-book'
    Keys '^,'
    Find-Id 'SettingsScroller' | Out-Null
    Snap '65-high-contrast-settings'
    Open-Writer '^2' 'Dune'
    Keys '^{HOME}'
    Snap '60-high-contrast-writer'
    Keys '{DOWN 4}^+f'
    Start-Sleep -Seconds 1
    Snap '61-high-contrast-focus'
    Keys '^1'
    Wait-Name 'ShelfHeading' 'Reading now' | Out-Null
    Keys '%{LEFT}'
    Wait-Name 'WelcomeHeading' "Who's reading?" | Out-Null
    Snap '66-high-contrast-profiles'
    Write-Host 'ok    High Contrast screenshots'
}
catch { Write-Host "skip  High Contrast screenshots: $_" }
finally {
    Stop-Bookshelf
    [Contrast]::Set($false) | Out-Null
}

if ($failures.Count) {
    Write-Host ''
    Write-Host "$($failures.Count) step(s) failed:"
    $failures | ForEach-Object { Write-Host "  $_" }
    exit 1
}
Write-Host 'Every step passed.'
