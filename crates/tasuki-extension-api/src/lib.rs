//! Messages between Tasuki and its extensions (plan.md 6.10).
//!
//! An extension is any program. Tasuki starts it, writes [`ToExtension`]
//! messages to its standard input and reads [`FromExtension`] messages from
//! its standard output: one JSON object per line, UTF-8, each with a `type`
//! field. Anything an extension writes to standard error goes to Tasuki's
//! log.
//!
//! The protocol is the JSON, so extensions can be written in any language;
//! this crate only saves Rust extensions from writing the types themselves.
//! See `PROTOCOL.md` next to this crate for the full description.
//!
//! Compatibility: a side that receives a message type it does not know
//! ignores it, and unknown fields are ignored, so either side can add
//! messages and fields without breaking the other. [`PROTOCOL_VERSION`] only
//! changes for changes that would break that.

use serde::{Deserialize, Serialize};

/// The protocol version this crate speaks.
pub const PROTOCOL_VERSION: u32 = 1;

/// How an item's text is coloured on the bar. There is deliberately no
/// red: the bar uses yellow for anything that needs attention.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Ordinary text.
    #[default]
    Normal,
    /// Less important text, in grey.
    Dim,
    /// Something that needs attention, in yellow.
    Attention,
}

/// A mouse button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    Left,
    Right,
}

/// A message from Tasuki to an extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToExtension {
    /// The first message, sent once at start.
    Hello {
        protocol: u32,
        /// Tasuki's version, for example `0.1.0`.
        tasuki: String,
    },
    /// The user clicked one of the extension's items.
    Click { item: String, button: Button },
    /// Tasuki is closing or no longer wants the extension: exit soon. Tasuki
    /// also closes standard input, and ends the process if it is still
    /// running a second later.
    Shutdown,
}

/// A message from an extension to Tasuki.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromExtension {
    /// Optional: the extension's name and protocol version, for Tasuki's
    /// log and settings window.
    Hello {
        protocol: u32,
        #[serde(default)]
        name: String,
    },
    /// Shows an item on the bar, or replaces the one with the same `id`.
    SetItem {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        tooltip: String,
        #[serde(default)]
        role: Role,
        /// A colour such as `#4A90D9` for a thin line around the item, to
        /// tell an extension's items from the others.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outline: Option<String>,
    },
    /// Removes an item from the bar.
    RemoveItem { id: String },
}

/// One line read from the other side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Received<T> {
    Message(T),
    /// Valid JSON with a `type` this side does not know: ignore it.
    Unknown {
        kind: String,
    },
    /// Not a message at all; the text says why.
    Invalid(String),
}

/// Encodes a message as one line, without the line ending.
pub fn encode<T: Serialize>(message: &T) -> String {
    // These types always serialize: plain strings, numbers and enums.
    serde_json::to_string(message).unwrap_or_default()
}

/// Decodes one line.
pub fn decode<T: for<'de> Deserialize<'de>>(line: &str) -> Received<T> {
    let value: serde_json::Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => return Received::Invalid(format!("not JSON: {error}")),
    };
    let Some(kind) = value.get("type").and_then(serde_json::Value::as_str) else {
        return Received::Invalid("no \"type\" field".to_owned());
    };
    let kind = kind.to_owned();
    match serde_json::from_value::<T>(value) {
        Ok(message) => Received::Message(message),
        // serde reports an unknown tag as "unknown variant `<type>`"; an
        // unknown value elsewhere (such as a role) names that value instead.
        Err(error)
            if error
                .to_string()
                .contains(&format!("unknown variant `{kind}`")) =>
        {
            Received::Unknown { kind }
        }
        Err(error) => Received::Invalid(format!("bad \"{kind}\" message: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_look_like_the_documentation() {
        assert_eq!(
            encode(&ToExtension::Hello {
                protocol: 1,
                tasuki: "0.1.0".into()
            }),
            r#"{"type":"hello","protocol":1,"tasuki":"0.1.0"}"#
        );
        assert_eq!(
            encode(&ToExtension::Click {
                item: "cpu".into(),
                button: Button::Left
            }),
            r#"{"type":"click","item":"cpu","button":"left"}"#
        );
        assert_eq!(encode(&ToExtension::Shutdown), r#"{"type":"shutdown"}"#);
        assert_eq!(
            encode(&FromExtension::SetItem {
                id: "a".into(),
                text: "RAM".into(),
                tooltip: String::new(),
                role: Role::Attention,
                outline: None
            }),
            r#"{"type":"set_item","id":"a","text":"RAM","role":"attention"}"#
        );
        assert_eq!(
            encode(&FromExtension::SetItem {
                id: "a".into(),
                text: "RAM".into(),
                tooltip: String::new(),
                role: Role::Normal,
                outline: Some("#4A90D9".into())
            }),
            r##"{"type":"set_item","id":"a","text":"RAM","role":"normal","outline":"#4A90D9"}"##
        );
    }

    #[test]
    fn decodes_with_defaults_and_extra_fields() {
        assert_eq!(
            decode::<FromExtension>(r#"{"type":"set_item","id":"a","text":"Hi","future":true}"#),
            Received::Message(FromExtension::SetItem {
                id: "a".into(),
                text: "Hi".into(),
                tooltip: String::new(),
                role: Role::Normal,
                outline: None
            })
        );
        assert_eq!(
            decode::<FromExtension>(r#"{"type":"hello","protocol":1}"#),
            Received::Message(FromExtension::Hello {
                protocol: 1,
                name: String::new()
            })
        );
    }

    #[test]
    fn unknown_and_invalid_lines() {
        assert_eq!(
            decode::<FromExtension>(r#"{"type":"set_menu","items":[]}"#),
            Received::Unknown {
                kind: "set_menu".into()
            }
        );
        assert!(matches!(
            decode::<FromExtension>("hello"),
            Received::Invalid(_)
        ));
        assert!(matches!(
            decode::<FromExtension>("{}"),
            Received::Invalid(_)
        ));
        assert!(matches!(
            decode::<FromExtension>(r#"{"type":"set_item","id":"a"}"#),
            Received::Invalid(_)
        ));
        assert!(matches!(
            decode::<FromExtension>(r#"{"type":"set_item","id":"a","text":"x","role":"red"}"#),
            Received::Invalid(_)
        ));
    }

    #[test]
    fn round_trips() {
        let messages = [
            ToExtension::Hello {
                protocol: PROTOCOL_VERSION,
                tasuki: "1.2.3".into(),
            },
            ToExtension::Click {
                item: "x".into(),
                button: Button::Right,
            },
            ToExtension::Shutdown,
        ];
        for message in messages {
            assert_eq!(decode(&encode(&message)), Received::Message(message));
        }
    }
}
