param(
    [string] $Port = "COM3",
    [int] $Baud = 115200,
    [int] $MonitorSeconds = 12,
    [switch] $NoFlash
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$Manifest = Join-Path $Root "apps/pose-esp32c6/Cargo.toml"
$Artifact = Join-Path $Root "apps/pose-esp32c6/target/riscv32imac-unknown-none-elf/release/led-selftest"

Push-Location $Root
try {
    Write-Host "Building led-selftest..."
    cargo build --release --manifest-path $Manifest --bin led-selftest

    if (-not $NoFlash) {
        Write-Host "Flashing led-selftest to $Port..."
        espflash flash --no-stub -p $Port --baud $Baud --flash-size 16mb $Artifact
        espflash reset -p $Port
    }

    Write-Host "Reading serial output from $Port for $MonitorSeconds seconds..."
    $serial = [System.IO.Ports.SerialPort]::new(
        $Port,
        $Baud,
        [System.IO.Ports.Parity]::None,
        8,
        [System.IO.Ports.StopBits]::One
    )
    $serial.ReadTimeout = 200
    $serial.DtrEnable = $false
    $serial.RtsEnable = $false
    $serial.Open()
    try {
        $deadline = (Get-Date).AddSeconds($MonitorSeconds)
        while ((Get-Date) -lt $deadline) {
            $text = $serial.ReadExisting()
            if ($text.Length -gt 0) {
                Write-Output $text
            }
            Start-Sleep -Milliseconds 100
        }
    } finally {
        $serial.Close()
    }

    Write-Host ""
    Write-Host "Expected visual sequence for common-cathode LEDs:"
    Write-Host "1. GPIO21 on, GPIO22 off for 1s"
    Write-Host "2. GPIO22 on, GPIO21 off for 1s"
    Write-Host "3. GPIO21 and GPIO22 both on for 1s"
    Write-Host "4. GPIO21 and GPIO22 both off for 1s"
} finally {
    Pop-Location
}
