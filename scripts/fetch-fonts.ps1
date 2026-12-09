param([switch]$Force)
$ErrorActionPreference = 'Stop'
$fonts = Join-Path (Split-Path -Parent $PSScriptRoot) 'assets/fonts'
New-Item -ItemType Directory -Force -Path $fonts | Out-Null

function Save-FontAsset([string]$Url, [string]$Name) {
    $target = Join-Path $fonts $Name
    if ((Test-Path -LiteralPath $target) -and -not $Force) { return }
    $download = "$target.download"
    try {
        Invoke-WebRequest -Uri $Url -OutFile $download
        Move-Item -LiteralPath $download -Destination $target -Force
    } finally {
        if (Test-Path -LiteralPath $download) { Remove-Item -LiteralPath $download }
    }
}

$noto = 'https://raw.githubusercontent.com/notofonts/noto-fonts/ffebf8c1ee449e544955a7e813c54f9b73848eac'
foreach ($weight in @('Regular', 'Medium', 'SemiBold', 'Bold', 'Italic', 'BoldItalic')) {
    Save-FontAsset "$noto/hinted/ttf/NotoSans/NotoSans-$weight.ttf" "NotoSans-$weight.ttf"
}
Save-FontAsset "$noto/LICENSE" 'OFL.txt'
$jetbrains = 'https://raw.githubusercontent.com/JetBrains/JetBrainsMono/v2.304'
Save-FontAsset "$jetbrains/fonts/ttf/JetBrainsMono-Regular.ttf" 'JetBrainsMono-Regular.ttf'
Save-FontAsset "$jetbrains/OFL.txt" 'JetBrainsMono-OFL.txt'
