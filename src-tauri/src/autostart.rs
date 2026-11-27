// The value name also matches the cleanup performed by Tauri's NSIS uninstaller.
use crate::store::{error, Result};
use std::{ffi::OsString, io::ErrorKind};
use winreg::{
    enums::{HKEY_CURRENT_USER, KEY_SET_VALUE},
    RegKey,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn enabled(name: &str) -> Result<bool> {
    let current = RegKey::predef(HKEY_CURRENT_USER);
    match current
        .open_subkey(RUN)
        .and_then(|key| key.get_value::<OsString, _>(name))
    {
        Ok(value) => Ok(!value.is_empty()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(error(e)),
    }
}

pub fn set(name: &str, enable: bool) -> Result<()> {
    let current = RegKey::predef(HKEY_CURRENT_USER);
    if enable {
        let path = std::env::current_exe().map_err(error)?;
        let mut command = OsString::from("\"");
        command.push(path);
        command.push("\" --autostart");
        let (key, _) = current.create_subkey(RUN).map_err(error)?;
        key.set_value(name, &command).map_err(error)
    } else {
        match current
            .open_subkey_with_flags(RUN, KEY_SET_VALUE)
            .and_then(|key| key.delete_value(name))
        {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            other => other.map_err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn register_and_remove_own_test_command() {
        let name = format!("MyTip-Test-{}-{}", std::process::id(), crate::store::now());
        assert!(!enabled(&name).unwrap());
        set(&name, true).unwrap();
        let command: OsString = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(RUN)
            .unwrap()
            .get_value(&name)
            .unwrap();
        set(&name, false).unwrap();
        assert!(!enabled(&name).unwrap());
        assert_eq!(
            command.to_string_lossy(),
            format!(
                "\"{}\" --autostart",
                std::env::current_exe().unwrap().display()
            )
        );
    }
}
