//! Extension settings (plan.md 6.10): which programs Tasuki runs.

use serde::{Deserialize, Serialize};

/// One extension program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtensionConfig {
    pub enabled: bool,
    /// The program to run.
    pub program: String,
    /// Arguments passed to it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

impl Default for ExtensionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            program: String::new(),
            args: Vec::new(),
        }
    }
}

/// Drops extensions without a program. Returns a message for each.
pub fn sanitize(list: &mut Vec<ExtensionConfig>) -> Vec<String> {
    let mut issues = Vec::new();
    list.retain(|extension| {
        let keep = !extension.program.trim().is_empty();
        if !keep {
            issues.push("an extension without a program was ignored".to_owned());
        }
        keep
    });
    issues
}

/// Splits an argument line as typed in the settings: spaces separate
/// arguments, and double quotes keep spaces inside one.
pub fn split_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        args.push(current);
    }
    args
}

/// The opposite of [`split_args`]: quotes arguments that need it.
pub fn join_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.is_empty() || arg.contains(char::is_whitespace) {
                format!("\"{arg}\"")
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_with_quotes() {
        assert_eq!(
            split_args(r#"--ram-below 2048  --name "Big PC" """#),
            vec!["--ram-below", "2048", "--name", "Big PC", ""]
        );
        assert!(split_args("   ").is_empty());
    }

    #[test]
    fn join_and_split_round_trip() {
        let args: Vec<String> = ["a", "b c", "", "d"].map(String::from).to_vec();
        assert_eq!(split_args(&join_args(&args)), args);
    }

    #[test]
    fn sanitize_drops_empty_programs() {
        let mut list = vec![
            ExtensionConfig::default(),
            ExtensionConfig {
                program: "monitor.exe".into(),
                ..ExtensionConfig::default()
            },
        ];
        assert_eq!(sanitize(&mut list).len(), 1);
        assert_eq!(list.len(), 1);
    }
}
