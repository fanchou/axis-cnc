# Offline build of the 8-bit coverage mask for the cabinet, decals and pendant.
# The renderer ships just the printed labels. No font files are required at runtime.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$bitmap = [System.Drawing.Bitmap]::new(2048,1024,[System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$canvas = [System.Drawing.Graphics]::FromImage($bitmap)
$canvas.Clear([System.Drawing.Color]::Black)
$canvas.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$format = [System.Drawing.StringFormat]::GenericTypographic.Clone()
$format.Alignment = $format.LineAlignment = [System.Drawing.StringAlignment]::Center
$format.FormatFlags = [System.Drawing.StringFormatFlags]::NoWrap
function Write-Engraving([string]$label, $x,$y,$w,$h,$em, $family='Segoe UI', $style='Regular'){
    $font=[System.Drawing.Font]::new($family,[single]$em,[System.Drawing.FontStyle]$style,[System.Drawing.GraphicsUnit]::Pixel)
    $bounds=[System.Drawing.RectangleF]::new($x,$y,$w,$h)
    $canvas.DrawString($label,$font,[System.Drawing.Brushes]::White,$bounds,$format)
    $font.Dispose()
}
Write-Engraving 'A X I S' 0 0 768 220 205 'Arial' 'Bold'
Write-Engraving 'V5  290' 768 0 640 220 160 'Bahnschrift'
Write-Engraving '5-AXIS' 1416 0 620 154 118 'Arial' 'Bold'
Write-Engraving 'M A C H I N I N G   C E N T R E' 1416 154 620 66 36
Write-Engraving '电主轴   /   SPINDLE' 0 232 498 56 42 'Microsoft YaHei UI' 'Bold'
Write-Engraving 'H S K    •    2 4  0 0 0   m i n ⁻ ¹' 0 294 498 55 30 'Arial'
Write-Engraving '注意旋转部件' 521 228 300 68 45 'Microsoft YaHei UI' 'Bold'
Write-Engraving 'ROTATING PARTS' 521 296 300 53 32 'Arial' 'Bold'
Write-Engraving 'A X I S     /     C N C' 836 226 528 122 52 'Arial' 'Bold'
Write-Engraving '紧急停止' 1364 230 326 63 43 'Microsoft YaHei UI' 'Bold'
Write-Engraving 'EMERGENCY STOP' 1364 293 326 53 30 'Arial' 'Bold'
Write-Engraving '主轴倍率' 1704 226 320 62 43 'Microsoft YaHei UI'
Write-Engraving '进给倍率' 1704 290 320 62 43 'Microsoft YaHei UI'
# Pendant screen. Dynamic position, spindle and progress overlay are drawn by the GPU.
Write-Engraving 'AXIS    /    自动加工' 0 362 322 60 29 'Microsoft YaHei UI' 'Bold'
Write-Engraving 'G54     mm      |      五轴联动' 603 362 384 60 25 'Microsoft YaHei UI'
Write-Engraving '机床坐标' 20 429 161 47 24 'Microsoft YaHei UI'
Write-Engraving '实际值' 298 429 144 47 24 'Microsoft YaHei UI'
Write-Engraving '回转工作台' 511 429 191 47 24 'Microsoft YaHei UI'
Write-Engraving '程序进度' 507 818 170 48 25 'Microsoft YaHei UI'
foreach($i in 0..5) {
    Write-Engraving ('XYZACS'[$i]) 19 (484+$i*67) 68 63 40 'Arial' 'Bold'
}
foreach($i in 0..7) {
    $label = @('机床','参数','程序','仿真','刀具','偏置','诊断','设置')[$i]
    Write-Engraving $label ($i*128) 938 128 58 26 'Microsoft YaHei UI'
}
$keys = @('QWERTYUIOP789','ASDFGHJKL=456','ZXCVBNM+-/123','<>():#.[]*0,?')
foreach($row in 0..3) {
    foreach($col in 0..12) {
        Write-Engraving ($keys[$row][$col]) (1040+76*$col) (370+76*$row) 76 76 41 'Arial' 'Bold'
    }
}
foreach($i in 0..9) {
    $label = @('复位','手动','自动','单段','回零','刀库','坐标','倍率','循环启动','进给保持')[$i]
    Write-Engraving $label (1040+200*($i%5)) (680+84*[math]::Floor($i/5)) 200 84 42 'Microsoft YaHei UI' 'Bold'
}
Write-Engraving 'A X I S    M A C H I N E    T O O L S' 1040 860 990 68 50 'Arial' 'Bold'
Write-Engraving 'V5  290     |     五轴立式加工中心' 1040 928 990 80 58 'Microsoft YaHei UI'
$canvas.Dispose()
$bits=$bitmap.LockBits([System.Drawing.Rectangle]::new(0,0,2048,1024),[System.Drawing.Imaging.ImageLockMode]::ReadOnly,$bitmap.PixelFormat)
$raw=[byte[]]::new(2048*1024*4)
[System.Runtime.InteropServices.Marshal]::Copy($bits.Scan0,$raw,0,$raw.Length)
$bitmap.UnlockBits($bits)
$bitmap.Dispose()
$mask=[byte[]]::new(2048*1024)
for ($i=0;$i -lt $mask.Length;$i++) { $mask[$i]=$raw[4*$i] }
# Store run length minus one and intensity. Labels are mostly whitespace.
$encoded=[System.IO.MemoryStream]::new()
for ($i=0;$i -lt $mask.Length;) {
    $n=1
    while ($n -lt 256 -and $i+$n -lt $mask.Length -and $mask[$i+$n] -eq $mask[$i]) { $n++ }
    $encoded.WriteByte($n-1)
    $encoded.WriteByte($mask[$i])
    $i+=$n
}
[System.IO.File]::WriteAllBytes((Join-Path $PSScriptRoot '../src/lettering.rle'),$encoded.ToArray())
$encoded.Dispose()
