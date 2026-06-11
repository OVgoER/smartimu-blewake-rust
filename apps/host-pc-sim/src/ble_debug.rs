//! PC BLE central debugger for a real SmartIMU node.

use std::time::Duration;

use btleplug::api::{
    Central, CharPropFlags, Characteristic, Manager as _, Peripheral as _, ScanFilter,
    WriteType,
};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use smartimu_protocol::{
    HostRequest, LinkMessage, NodeConfigPatch, decode_message_with_header,
    encode_message_with_header,
};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use uuid::Uuid;

const DEFAULT_NODE_NAME: &str = "SMARTIMU_NODE";
const SMARTIMU_SERVICE_UUID: Uuid = Uuid::from_u128(0x0000fff0_0000_1000_8000_00805f9b34fb);
const UPLINK_CHAR_UUID: Uuid = Uuid::from_u128(0x0000fff1_0000_1000_8000_00805f9b34fb);
const DOWNLINK_CHAR_UUID: Uuid = Uuid::from_u128(0x0000fff2_0000_1000_8000_00805f9b34fb);

#[derive(Debug, Clone)]
struct Args {
    name: String,
    address: Option<String>,
    scan_secs: u64,
}

impl Args {
    fn parse() -> Self {
        let mut args = std::env::args().skip(1);
        let mut parsed = Self {
            name: DEFAULT_NODE_NAME.into(),
            address: None,
            scan_secs: 15,
        };

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--name" => {
                    parsed.name = args
                        .next()
                        .unwrap_or_else(|| panic!("--name requires a value"));
                }
                "--addr" | "--address" => {
                    parsed.address = Some(
                        args.next()
                            .unwrap_or_else(|| panic!("--addr requires a value")),
                    );
                }
                "--scan-secs" => {
                    parsed.scan_secs = args
                        .next()
                        .unwrap_or_else(|| panic!("--scan-secs requires a value"))
                        .parse()
                        .unwrap_or_else(|_| panic!("--scan-secs requires an integer value"));
                }
                "--help" | "-h" => {
                    print_usage_and_exit();
                }
                other => {
                    eprintln!("unknown argument: {other}");
                    print_usage_and_exit();
                }
            }
        }

        parsed
    }
}

#[derive(Debug)]
enum ConsoleCommand {
    Request(HostRequest),
    Patch(NodeConfigPatch),
    Quit,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();

    println!("SmartIMU PC BLE debugger");
    println!("target name: {}", args.name);
    if let Some(address) = &args.address {
        println!("target addr: {address}");
    }
    println!("service: {SMARTIMU_SERVICE_UUID}");
    println!("uplink notify: {UPLINK_CHAR_UUID}");
    println!("downlink write: {DOWNLINK_CHAR_UUID}");

    let adapter = first_adapter().await?;
    let peripheral = find_node(&adapter, &args).await?;
    connect(&peripheral).await?;

    let (uplink, downlink) = find_smartimu_chars(&peripheral)?;
    peripheral.subscribe(&uplink).await?;
    println!("subscribed notify on {}", uplink.uuid);

    let (cmd_tx, cmd_rx) = mpsc::channel(8);
    tokio::spawn(read_console_commands(cmd_tx));

    run_connected(peripheral, downlink, cmd_rx).await
}

async fn first_adapter() -> Result<Adapter, Box<dyn std::error::Error>> {
    let manager = Manager::new().await?;
    let adapters = manager.adapters().await?;
    adapters
        .into_iter()
        .next()
        .ok_or_else(|| "no BLE adapter found".into())
}

async fn find_node(
    adapter: &Adapter,
    args: &Args,
) -> Result<Peripheral, Box<dyn std::error::Error>> {
    println!("scanning for {}s...", args.scan_secs);
    adapter.start_scan(ScanFilter::default()).await?;
    tokio::time::sleep(Duration::from_secs(args.scan_secs)).await;

    let peripherals = adapter.peripherals().await?;
    for peripheral in peripherals {
        let Some(properties) = peripheral.properties().await? else {
            continue;
        };

        let addr = properties.address.to_string();
        let name = properties.local_name.unwrap_or_default();
        let services = properties.services;
        let service_match = services.contains(&SMARTIMU_SERVICE_UUID);
        let address_match = args
            .address
            .as_ref()
            .is_some_and(|wanted| addr.eq_ignore_ascii_case(wanted));
        let name_match = name == args.name;

        if address_match || name_match || service_match {
            println!(
                "found node addr={} name={} service_match={}",
                addr,
                if name.is_empty() { "<none>" } else { &name },
                service_match
            );
            adapter.stop_scan().await?;
            return Ok(peripheral);
        }
    }

    adapter.stop_scan().await?;
    Err(format!(
        "node not found, expected name '{}' or service {}",
        args.name, SMARTIMU_SERVICE_UUID
    )
    .into())
}

async fn connect(peripheral: &Peripheral) -> Result<(), Box<dyn std::error::Error>> {
    println!("connecting to {}...", peripheral.address());
    if !peripheral.is_connected().await? {
        peripheral.connect().await?;
    }
    peripheral.discover_services().await?;
    println!("connected");
    Ok(())
}

fn find_smartimu_chars(
    peripheral: &Peripheral,
) -> Result<(Characteristic, Characteristic), Box<dyn std::error::Error>> {
    let chars = peripheral.characteristics();

    let uplink = chars
        .iter()
        .find(|c| c.uuid == UPLINK_CHAR_UUID && c.properties.contains(CharPropFlags::NOTIFY))
        .cloned()
        .ok_or_else(|| format!("notify characteristic not found: {UPLINK_CHAR_UUID}"))?;

    let downlink = chars
        .iter()
        .find(|c| c.uuid == DOWNLINK_CHAR_UUID && c.properties.contains(CharPropFlags::WRITE))
        .cloned()
        .ok_or_else(|| format!("write characteristic not found: {DOWNLINK_CHAR_UUID}"))?;

    Ok((uplink, downlink))
}

async fn run_connected(
    peripheral: Peripheral,
    downlink: Characteristic,
    mut cmd_rx: mpsc::Receiver<ConsoleCommand>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut notifications = peripheral.notifications().await?;
    let mut status_tick = tokio::time::interval(Duration::from_secs(3));

    print_commands();
    send_host_request(&peripheral, &downlink, HostRequest::GetStatus).await?;
    send_host_request(&peripheral, &downlink, HostRequest::SendTelemetryNow).await?;

    loop {
        tokio::select! {
            notification = notifications.next() => {
                let Some(notification) = notification else {
                    println!("notification stream closed");
                    break;
                };
                handle_notification(&notification.value);
            }
            Some(command) = cmd_rx.recv() => {
                match command {
                    ConsoleCommand::Request(request) => {
                        send_host_request(&peripheral, &downlink, request).await?;
                    }
                    ConsoleCommand::Patch(patch) => {
                        send_message(&peripheral, &downlink, &LinkMessage::SetNodeConfig(patch)).await?;
                    }
                    ConsoleCommand::Quit => {
                        println!("disconnecting...");
                        let _ = peripheral.disconnect().await;
                        break;
                    }
                }
            }
            _ = status_tick.tick() => {
                if !peripheral.is_connected().await? {
                    println!("disconnected");
                    break;
                }
            }
            _ = tokio::signal::ctrl_c() => {
                println!("ctrl-c received, disconnecting...");
                let _ = peripheral.disconnect().await;
                break;
            }
        }
    }

    Ok(())
}

fn handle_notification(bytes: &[u8]) {
    println!("notify {} bytes: {}", bytes.len(), hex(bytes));
    match decode_message_with_header(bytes) {
        Ok(message) => print_message(&message),
        Err(error) => println!("decode error: {:?}", error.code),
    }
}

fn print_message(message: &LinkMessage) {
    match message {
        LinkMessage::NodeHello(hello) => println!(
            "node_hello id={} protocol={} fw={}.{}.{} capabilities=0x{:02X} state={}",
            hello.node_id,
            hello.protocol_version,
            hello.firmware_version.major,
            hello.firmware_version.minor,
            hello.firmware_version.patch,
            hello.capabilities,
            hello.state
        ),
        LinkMessage::NodeTelemetry(telemetry) => println!(
            "node_telemetry ts={} accel_mag={} orientation={:?} gyro={:?} rssi={:?}",
            telemetry.timestamp_ms,
            telemetry.accel_magnitude,
            telemetry.orientation,
            telemetry.gyro,
            telemetry.rssi
        ),
        LinkMessage::NodeStatus(status) => println!(
            "node_status state={} uptime={}s deep_sleep={} motion={} revision={} error={}",
            status.state,
            status.uptime_seconds,
            status.deep_sleep_count,
            status.motion_detect_count,
            status.profile_revision,
            status.error_code
        ),
        LinkMessage::NodeBattery(battery) => println!(
            "node_battery percent={} voltage={} charging={} critical={}",
            battery.level_percent, battery.voltage_mv, battery.is_charging, battery.is_critical
        ),
        LinkMessage::Ack(ack) => println!(
            "ack original=0x{:02X} sequence={} result={}",
            ack.original_msg_type, ack.sequence, ack.result
        ),
        LinkMessage::Error(error) => {
            println!("error code={} message={}", error.error_code, error.as_str())
        }
        LinkMessage::HostRequest(_) | LinkMessage::SetNodeConfig(_) => {
            println!("unexpected host-origin message: {:?}", message)
        }
    }
}

async fn send_host_request(
    peripheral: &Peripheral,
    downlink: &Characteristic,
    request: HostRequest,
) -> Result<(), Box<dyn std::error::Error>> {
    send_message(peripheral, downlink, &LinkMessage::HostRequest(request)).await
}

async fn send_message(
    peripheral: &Peripheral,
    downlink: &Characteristic,
    message: &LinkMessage,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut buf = [0u8; smartimu_protocol::MAX_PAYLOAD_SIZE];
    let len = encode_message_with_header(message, &mut buf)
        .map_err(|error| format!("encode error: {:?}", error.code))?;
    peripheral
        .write(downlink, &buf[..len], WriteType::WithResponse)
        .await?;
    println!("write {} bytes: {:?}", len, message);
    Ok(())
}

async fn read_console_commands(tx: mpsc::Sender<ConsoleCommand>) {
    let stdin = BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();

    while let Ok(Some(line)) = lines.next_line().await {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        match parse_console_command(line) {
            Ok(command) => {
                let quit = matches!(command, ConsoleCommand::Quit);
                if tx.send(command).await.is_err() || quit {
                    break;
                }
            }
            Err(message) => {
                println!("{message}");
                print_commands();
            }
        }
    }
}

fn parse_console_command(line: &str) -> Result<ConsoleCommand, &'static str> {
    let mut parts = line.split_whitespace();
    match parts.next() {
        Some("status") => Ok(ConsoleCommand::Request(HostRequest::GetStatus)),
        Some("telemetry") => Ok(ConsoleCommand::Request(HostRequest::SendTelemetryNow)),
        Some("sleep") => Ok(ConsoleCommand::Request(HostRequest::EnterDeepSleep)),
        Some("reboot") => Ok(ConsoleCommand::Request(HostRequest::Reboot)),
        Some("patch") => {
            let sequence = parse_u32(parts.next())?;
            let section = parse_u8(parts.next())?;
            let field_index = parse_u8(parts.next())?;
            let value_u32 = parse_u32(parts.next())?;
            let value_f32 = parse_f32(parts.next())?;
            Ok(ConsoleCommand::Patch(NodeConfigPatch {
                sequence,
                section,
                field_index,
                value_u32,
                value_f32,
            }))
        }
        Some("quit") | Some("exit") => Ok(ConsoleCommand::Quit),
        _ => Err("unknown command"),
    }
}

fn parse_u8(value: Option<&str>) -> Result<u8, &'static str> {
    value
        .ok_or("missing integer argument")?
        .parse()
        .map_err(|_| "invalid integer argument")
}

fn parse_u32(value: Option<&str>) -> Result<u32, &'static str> {
    value
        .ok_or("missing integer argument")?
        .parse()
        .map_err(|_| "invalid integer argument")
}

fn parse_f32(value: Option<&str>) -> Result<f32, &'static str> {
    value
        .ok_or("missing float argument")?
        .parse()
        .map_err(|_| "invalid float argument")
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn print_commands() {
    println!("commands: status | telemetry | sleep | reboot | patch <seq> <section> <field> <u32> <f32> | quit");
}

fn print_usage_and_exit() -> ! {
    println!("usage:");
    println!("  smartimu-ble-debug [--name SMARTIMU_NODE] [--addr AA:BB:CC:DD:EE:FF] [--scan-secs 15]");
    std::process::exit(0);
}
