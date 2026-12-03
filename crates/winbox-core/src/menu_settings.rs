//! Launch settings shared by the launcher and game menus.

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::Path;
use std::sync::Mutex;

pub mod presets;

fn setting(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    (key.starts_with("WINBOX_") && key.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'))
        .then(|| (key, value.trim()))
}

/// Reads the player's settings in file order. A later entry takes precedence.
pub fn parse(text: &str) -> Vec<(String, String)> {
    text.lines().filter_map(setting).map(|(key, value)| (key.to_owned(), value.to_owned())).collect()
}

/// Reads the current preferences, falling back to the previous filename on upgrade.
pub fn read(file: &Path) -> Vec<(String, String)> {
    parse(&settings_text(file).unwrap_or_default())
}

fn settings_text(file: &Path) -> io::Result<String> {
    let legacy_filename = "victory-settings.txt";
    let text = match fs::read_to_string(file) {
        Err(err) if err.kind() == ErrorKind::NotFound && file.file_name().is_some_and(|name| name == "winbox-settings.txt") => {
            let sibling = fs::read_to_string(file.with_file_name(legacy_filename));
            match sibling {
                Err(err) if err.kind() == ErrorKind::NotFound && crate::config::home_override().is_none() => {
                    let legacy_home = crate::config::legacy_home().filter(|home| {
                        home.with_file_name("winbox").as_path() == file.parent().unwrap_or_else(|| Path::new("."))
                    });
                    match legacy_home {
                        Some(home) => fs::read_to_string(home.join(legacy_filename)),
                        None => Err(err),
                    }
                }
                result => result,
            }
        }
        result => result,
    }?;
    let mut normalized = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let content = line.trim_start();
        if let Some((key, _)) = content.split_once('=')
            && let Some(suffix) = key.trim_end().strip_prefix("VICTORY_")
            && !suffix.is_empty()
            && suffix.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            normalized.push_str(&line[..line.len() - content.len()]);
            normalized.push_str("WINBOX_");
            normalized.push_str(&content["VICTORY_".len()..]);
        } else {
            normalized.push_str(line);
        }
    }
    Ok(normalized)
}

/// Replaces changed entries while preserving other settings and comments.
/// Readers see either complete version of the file.
pub fn update(file: &Path, changes: &[(&str, &str)]) -> io::Result<()> {
    update_removing(file, changes, &[])
}

/// Applies changes and drops superseded settings in the same write.
pub fn update_removing(file: &Path, changes: &[(&str, &str)], removals: &[&str]) -> io::Result<()> {
    if changes.is_empty() && removals.is_empty() {
        return Ok(());
    }
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(|err| err.into_inner());
    let current = match settings_text(file) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err),
    };
    let mut text = String::with_capacity(current.len() + 96);
    for line in current.lines() {
        if setting(line).is_some_and(|(key, _)| removals.contains(&key) || changes.iter().any(|&(changed, _)| changed == key)) {
            continue;
        }
        text.push_str(line);
        text.push_str("\r\n");
    }
    for &(key, value) in changes {
        text.push_str(key);
        text.push('=');
        text.push_str(value);
        text.push_str("\r\n");
    }
    let parent = file.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut pending = tempfile::NamedTempFile::new_in(parent)?;
    pending.write_all(text.as_bytes())?;
    pending.as_file().sync_all()?;
    pending.persist(file).map_err(|err| err.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updating_overrides_preserves_comments_and_unrelated_entries() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.txt");
        fs::write(&file, "# Preferences\nWINBOX_TEST=1\nWINBOX_KEEP=x\nWINBOX_TEST=2").unwrap();
        update(&file, &[("WINBOX_TEST", ""), ("WINBOX_NEW", "4")]).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "# Preferences\r\nWINBOX_KEEP=x\r\nWINBOX_TEST=\r\nWINBOX_NEW=4\r\n");
    }

    #[test]
    fn reads_then_saves_legacy_preferences_under_the_current_name() {
        let folder = tempfile::tempdir().unwrap();
        let old = folder.path().join("victory-settings.txt");
        let current = folder.path().join("winbox-settings.txt");
        let legacy = "# Preferences\nVICTORY_FPS=30\nVICTORY_CUSTOM=keep\n";
        fs::write(&old, legacy).unwrap();

        assert_eq!(read(&current)[0], ("WINBOX_FPS".into(), "30".into()));
        assert!(!current.exists());
        update(&current, &[("WINBOX_FPS", "60")]).unwrap();
        assert_eq!(
            fs::read_to_string(&current).unwrap(),
            "# Preferences\r\nWINBOX_CUSTOM=keep\r\nWINBOX_FPS=60\r\n"
        );
        assert_eq!(fs::read_to_string(&old).unwrap(), legacy);
        assert_eq!(read(&current)[1], ("WINBOX_FPS".into(), "60".into()));
    }

    #[test]
    fn an_unreadable_settings_file_survives_an_update() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.txt");
        fs::write(&file, [0xff]).unwrap();
        assert_eq!(update(&file, &[("WINBOX_TEST", "1")]).unwrap_err().kind(), ErrorKind::InvalidData);
        assert_eq!(fs::read(&file).unwrap(), [0xff]);
    }
}
