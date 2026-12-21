//! Turning key presses into the bytes a terminal program expects.

/// The bytes for a key press, or `None` when the key sends nothing (a lone modifier, say).
///
/// `key` is the key's name, `text` what typing it would insert and `application_cursor` whether the program asked for
/// the alternate arrow key sequences.
pub fn encode_key(key: &str, text: Option<&str>, control: bool, alt: bool, application_cursor: bool) -> Option<Vec<u8>> {
  // Arrow keys and friends use the program's chosen form.
  let arrow = |letter: u8| Some(vec![0x1b, if application_cursor { b'O' } else { b'[' }, letter]);
  let named: Option<Vec<u8>> = match key {
    "up" => arrow(b'A'),
    "down" => arrow(b'B'),
    "right" => arrow(b'C'),
    "left" => arrow(b'D'),
    "home" => arrow(b'H'),
    "end" => arrow(b'F'),
    "enter" => Some(vec![b'\r']),
    "tab" => Some(vec![b'\t']),
    "escape" => Some(vec![0x1b]),
    "backspace" => Some(vec![0x7f]),
    "delete" => Some(b"\x1b[3~".to_vec()),
    "pageup" => Some(b"\x1b[5~".to_vec()),
    "pagedown" => Some(b"\x1b[6~".to_vec()),
    "space" if !control => Some(vec![b' ']),
    _ => None,
  };
  if let Some(bytes) = named {
    return Some(with_alt(bytes, alt && !key.starts_with("page")));
  }
  // Control with a letter is the matching control character: Ctrl+C is the interrupt.
  if control {
    let mut chars = key.chars();
    return match (chars.next(), chars.next()) {
      (Some(c), None) if c.is_ascii_alphabetic() => Some(with_alt(vec![c.to_ascii_lowercase() as u8 - b'a' + 1], alt)),
      (Some('['), None) => Some(vec![0x1b]),
      (Some('\\'), None) => Some(vec![0x1c]),
      (Some(']'), None) => Some(vec![0x1d]),
      (Some(' '), None) => Some(vec![0]),
      _ if key == "space" => Some(vec![0]),
      _ => None,
    };
  }
  // Everything else is typed text. Function keys and lone modifiers have none.
  let text = text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))?;
  Some(with_alt(text.as_bytes().to_vec(), alt))
}

/// Option held down sends an escape first, which shells read as the Meta key.
fn with_alt(bytes: Vec<u8>, alt: bool) -> Vec<u8> {
  if !alt {
    return bytes;
  }
  let mut prefixed = vec![0x1b];
  prefixed.extend(bytes);
  prefixed
}
