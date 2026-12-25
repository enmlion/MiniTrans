const SERVICE: &str = "com.minitrans.desktop";

#[cfg(windows)]
pub fn get(account: &str) -> Result<Option<String>, String> {
    let entry = keyring::Entry::new(SERVICE, account)
        .map_err(|_| "无法访问 Windows 凭据管理器。".to_string())?;
    match entry.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("无法从 Windows 凭据管理器读取密钥。".to_string()),
    }
}

#[cfg(windows)]
pub fn set(account: &str, password: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(SERVICE, account)
        .map_err(|_| "无法访问 Windows 凭据管理器。".to_string())?;
    entry
        .set_password(password)
        .map_err(|_| "无法将密钥保存到 Windows 凭据管理器。".to_string())
}

#[cfg(windows)]
pub fn delete(account: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(SERVICE, account)
        .map_err(|_| "无法访问 Windows 凭据管理器。".to_string())?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err("无法从 Windows 凭据管理器删除密钥。".to_string()),
    }
}

#[cfg(not(windows))]
pub fn get(_account: &str) -> Result<Option<String>, String> {
    Err("当前平台未配置系统凭据存储。".to_string())
}

#[cfg(not(windows))]
pub fn set(_account: &str, _password: &str) -> Result<(), String> {
    Err("当前平台未配置系统凭据存储。".to_string())
}

#[cfg(not(windows))]
pub fn delete(_account: &str) -> Result<(), String> {
    Err("当前平台未配置系统凭据存储。".to_string())
}
