use serde::Deserialize;
use std::{collections::HashMap, fs, path::Path};

#[derive(Debug, Deserialize)]
pub struct Scenario {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub node: LogRequirement,
    #[serde(default)]
    pub host: LogRequirement,
}

#[derive(Debug, Default, Deserialize)]
pub struct LogRequirement {
    #[serde(default)]
    pub ordered: Vec<String>,
    #[serde(default)]
    pub unordered: Vec<String>,
}

#[derive(Debug, Default)]
pub struct VerificationReport {
    pub scenario_name: String,
    pub checks: Vec<String>,
}

impl VerificationReport {
    pub fn is_ok(&self) -> bool {
        self.checks.iter().all(|line| line.starts_with("OK "))
    }
}

pub fn load_scenario(path: impl AsRef<Path>) -> Result<Scenario, String> {
    let path = path.as_ref();
    let content = fs::read_to_string(path)
        .map_err(|err| format!("failed to read scenario {}: {}", path.display(), err))?;
    toml::from_str(&content)
        .map_err(|err| format!("failed to parse scenario {}: {}", path.display(), err))
}

pub fn verify_logs(
    scenario: &Scenario,
    logs: &HashMap<&str, String>,
) -> Result<VerificationReport, Vec<String>> {
    let mut report = VerificationReport {
        scenario_name: scenario.name.clone(),
        checks: Vec::new(),
    };
    let mut failures = Vec::new();

    verify_one("node", &scenario.node, logs.get("node"), &mut report, &mut failures);
    verify_one("host", &scenario.host, logs.get("host"), &mut report, &mut failures);

    if failures.is_empty() {
        Ok(report)
    } else {
        Err(failures)
    }
}

fn verify_one(
    label: &str,
    requirement: &LogRequirement,
    log: Option<&String>,
    report: &mut VerificationReport,
    failures: &mut Vec<String>,
) {
    if requirement.ordered.is_empty() && requirement.unordered.is_empty() {
        return;
    }

    let log = match log {
        Some(log) => log,
        None => {
            failures.push(format!("missing {} log capture", label));
            return;
        }
    };

    let mut offset = 0usize;
    for marker in &requirement.ordered {
        match log[offset..].find(marker) {
            Some(found) => {
                offset += found + marker.len();
                report
                    .checks
                    .push(format!("OK {} ordered marker: {}", label, marker));
            }
            None => failures.push(format!("{} log missing ordered marker: {}", label, marker)),
        }
    }

    for marker in &requirement.unordered {
        if log.contains(marker) {
            report
                .checks
                .push(format!("OK {} marker: {}", label, marker));
        } else {
            failures.push(format!("{} log missing marker: {}", label, marker));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{verify_logs, LogRequirement, Scenario};

    #[test]
    fn ordered_markers_must_appear_in_sequence() {
        let scenario = Scenario {
            name: "ordered".into(),
            description: String::new(),
            node: LogRequirement {
                ordered: vec!["A".into(), "B".into(), "C".into()],
                unordered: Vec::new(),
            },
            host: LogRequirement::default(),
        };
        let mut logs = HashMap::new();
        logs.insert("node", "A xx B yy C".to_string());

        assert!(verify_logs(&scenario, &logs).is_ok());
    }

    #[test]
    fn missing_marker_fails_verification() {
        let scenario = Scenario {
            name: "missing".into(),
            description: String::new(),
            node: LogRequirement {
                ordered: vec!["A".into(), "B".into()],
                unordered: vec!["C".into()],
            },
            host: LogRequirement::default(),
        };
        let mut logs = HashMap::new();
        logs.insert("node", "A only".to_string());

        assert!(verify_logs(&scenario, &logs).is_err());
    }
}
