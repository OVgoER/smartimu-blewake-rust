param(
    [string] $PosePort,

    [string] $ControllerPort,

    [string] $ExpectedChip = "esp32c6",

    [string] $ConfigPath = "tools/hil-config.json"
)

$ErrorActionPreference = "Stop"

function Read-HilConfig {
    param([string] $Path)

    if (-not (Test-Path -LiteralPath $Path)) {
        return $null
    }

    Get-Content -LiteralPath $Path -Raw | ConvertFrom-Json
}

function Read-BoardInfo {
    param([string] $Port)

    Write-Host "== $Port =="
    $previousErrorActionPreference = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $output = & espflash board-info -p $Port 2>&1
    $exit = $LASTEXITCODE
    $ErrorActionPreference = $previousErrorActionPreference
    $text = ($output | Out-String).Trim()
    Write-Host $text

    if ($exit -ne 0) {
        throw "espflash board-info failed for $Port"
    }

    $chip = [regex]::Match($text, "Chip type:\s+(\S+)").Groups[1].Value
    $mac = [regex]::Match($text, "MAC address:\s+([0-9a-fA-F:]+)").Groups[1].Value

    if (-not $chip) {
        throw "Could not parse chip type for $Port"
    }
    if (-not $mac) {
        throw "Could not parse MAC address for $Port"
    }
    if ($chip -ne $ExpectedChip) {
        throw "Unexpected chip on $Port`: expected $ExpectedChip, got $chip"
    }

    [pscustomobject]@{
        Port = $Port
        Chip = $chip
        Mac = $mac
    }
}

$config = Read-HilConfig -Path $ConfigPath
if ($config) {
    if (-not $PosePort) {
        $PosePort = $config.pose.port
    }
    if (-not $ControllerPort) {
        $ControllerPort = $config.controller.port
    }
    if ($config.pose.expectedChip) {
        $ExpectedChip = $config.pose.expectedChip
    }
}

if (-not $PosePort) {
    throw "PosePort is required when no config default is available"
}
if (-not $ControllerPort) {
    throw "ControllerPort is required when no config default is available"
}

$pose = Read-BoardInfo -Port $PosePort
$controller = Read-BoardInfo -Port $ControllerPort

if ($pose.Mac -eq $controller.Mac) {
    throw "Pose and controller ports report the same MAC address"
}

if ($config) {
    if ($config.pose.expectedMac -and ($pose.Mac.ToLowerInvariant() -ne $config.pose.expectedMac.ToLowerInvariant())) {
        throw "Pose port $PosePort MAC mismatch: expected $($config.pose.expectedMac), got $($pose.Mac)"
    }
    if ($config.controller.expectedMac -and ($controller.Mac.ToLowerInvariant() -ne $config.controller.expectedMac.ToLowerInvariant())) {
        throw "Controller port $ControllerPort MAC mismatch: expected $($config.controller.expectedMac), got $($controller.Mac)"
    }
}

Write-Host ""
Write-Host "HIL preflight passed"
Write-Host "PoseBoard:       $($pose.Port) $($pose.Chip) $($pose.Mac)"
Write-Host "ControllerBoard: $($controller.Port) $($controller.Chip) $($controller.Mac)"

if ($config) {
    Write-Host ""
    Write-Host "Hardware manifest"
    Write-Host "Pose IMU:        $($config.pose.imu.currentModel) INT=GPIO$($config.pose.imu.intGpio) SCL=GPIO$($config.pose.imu.sclGpio) SDA=GPIO$($config.pose.imu.sdaGpio)"
    if ($config.commonHardware.statusLed.kind) {
        Write-Host "Status LED:      $($config.commonHardware.statusLed.kind) GPIO$($config.commonHardware.statusLed.gpio)"
    } else {
        Write-Host "Status LED:      $($config.commonHardware.statusLed)"
    }
    Write-Host "Power latch:     $($config.commonHardware.powerLatchGpio)"
    Write-Host "Battery ADC:     $($config.commonHardware.batteryAdcGpio)"
}
