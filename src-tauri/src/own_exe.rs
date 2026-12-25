pub fn own_exe() -> std::io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    if cfg!(target_os = "linux") {
        if let Some(path) = exe.to_str().and_then(|p| p.strip_suffix(" (deleted)")) {
            return Ok(path.into());
        }
    }
    Ok(exe)
}
