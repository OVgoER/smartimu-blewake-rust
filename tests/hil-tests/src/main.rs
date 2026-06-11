use std::{collections::HashMap, env, fs, process::ExitCode};

use hil_tests::{load_scenario, verify_logs};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() != 4 {
        eprintln!("usage: verify-hil <scenario.toml> <node-log.txt> <host-log.txt>");
        return ExitCode::from(2);
    }

    let scenario = match load_scenario(&args[1]) {
        Ok(scenario) => scenario,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };

    let mut logs = HashMap::new();
    match fs::read_to_string(&args[2]) {
        Ok(log) => {
            logs.insert("node", log);
        }
        Err(error) => {
            eprintln!("failed to read node log {}: {}", &args[2], error);
            return ExitCode::from(1);
        }
    }
    match fs::read_to_string(&args[3]) {
        Ok(log) => {
            logs.insert("host", log);
        }
        Err(error) => {
            eprintln!("failed to read host log {}: {}", &args[3], error);
            return ExitCode::from(1);
        }
    }

    match verify_logs(&scenario, &logs) {
        Ok(report) => {
            println!("scenario: {}", report.scenario_name);
            for line in report.checks {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(failures) => {
            eprintln!("scenario failed: {}", scenario.name);
            for failure in failures {
                eprintln!("FAIL {failure}");
            }
            ExitCode::from(1)
        }
    }
}
