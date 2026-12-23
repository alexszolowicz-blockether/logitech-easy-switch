//! Changes single settings in `config.toml`, keeping the rest of the file,
//! comments included, as the user wrote it.

use anyhow::Context as _;
use les::config;
use toml_edit::{DocumentMut, Value};

pub fn set(key: &str, value: impl Into<Value>) -> anyhow::Result<()> {
    let path = config::path();
    let context = || path.display().to_string();
    let text = std::fs::read_to_string(&path).with_context(context)?;
    let text = with(&text, key, value.into())?;
    // Written aside first, so the daemon never reads half a file.
    let new = path.with_extension("toml.new");
    std::fs::write(&new, text).with_context(context)?;
    std::fs::rename(&new, &path).with_context(context)
}

fn with(text: &str, key: &str, mut value: Value) -> anyhow::Result<String> {
    let mut document: DocumentMut = text.parse().context("config.toml")?;
    if let Some(old) = document.get(key).and_then(|item| item.as_value()) {
        *value.decor_mut() = old.decor().clone();
    }
    document[key] = toml_edit::value(value);
    let text = document.to_string();
    // Never leave the daemon with a file it refuses.
    config::parse(&text)?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\
# my computers
listen = \"100.64.0.1:47811\" # here
peer = \"100.64.0.2:47811\"
channel = 1
peer_channel = 2
keyboard = { vendor = 0x046d, product = 0xb361 }
mouse = { vendor = 0x046d, product = 0xb034 }
dpi = 1000 # slow
";

    #[test]
    fn changes_one_line_and_keeps_its_comment() {
        let text = with(FILE, "dpi", 1600.into()).unwrap();
        assert_eq!(text, FILE.replace("1000", "1600"));
    }

    #[test]
    fn adds_a_missing_setting() {
        let text = with(FILE, "wheel", "ratchet".into()).unwrap();
        assert_eq!(text, format!("{FILE}wheel = \"ratchet\"\n"));
    }

    #[test]
    fn refuses_what_the_daemon_would_refuse() {
        assert!(with(FILE, "wheel_force", 200.into()).is_err());
    }
}
