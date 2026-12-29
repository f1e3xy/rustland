use std::{env, io, path::Path};
use windows_registry::CURRENT_USER;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Rustland";

fn command(path: &Path) -> io::Result<String> {
    let exe = path.to_str().ok_or(io::ErrorKind::InvalidData)?;
    Ok(format!("\"{exe}\""))
}

// The per-user Run entry belongs to Rustland. No machine-wide changes are needed.
pub fn set(enabled: bool) -> io::Result<()> {
    let key = CURRENT_USER.create(RUN).map_err(io::Error::other)?;
    let current = match key.get_string(NAME) {
        Ok(value) => Some(value),
        Err(e) if e.code().0 as u32 == 0x80070002 => None, // ERROR_FILE_NOT_FOUND
        Err(e) => return Err(io::Error::other(e)),
    };
    if enabled {
        let cmd = command(&env::current_exe()?)?;
        if current.as_ref() != Some(&cmd) {
            key.set_string(NAME, &cmd).map_err(io::Error::other)?;
        }
    } else if current.is_some() {
        key.remove_value(NAME).map_err(io::Error::other)?;
    }
    Ok(())
}

#[test]
fn executable_path_is_quoted() {
    let path = Path::new(r"C:\My Apps\Rustland.exe");
    assert_eq!(command(path).unwrap(), r#""C:\My Apps\Rustland.exe""#);
}
