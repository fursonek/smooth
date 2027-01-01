//! The wallet of the DeepSeek account already signed in to DeepSeek Harness on this PC.
use std::path::PathBuf;

use smooth_core::usage::dsh_token;

/// Harness talks to the official Platform through this fixed endpoint. The grant must be issued by the same origin.
const BALANCE_URL: &str = "https://platform.deepseek.com/api/v0/users/get_user_summary";

fn credential_file() -> Option<PathBuf> {
    let home = std::env::var_os("DSH_HOME").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".dsh")))?;
    Some(home.join(".credentials.yaml"))
}

/// Ask Platform for the wallet using Harness's own stored account grant. `None` when Harness is not
/// signed in, the grant is not for the official Platform, or the request fails. The token never leaves
/// this function except in the request header; nothing here logs it or writes it to disk.
pub fn balance() -> Option<String> {
    let grant = credential_file().and_then(super::util::read)?;
    let token = dsh_token(&grant)?;
    let headers = [
        ("x-dsh-auth-token", token.as_str()),
        ("x-client-bundle-id", ""),
        ("x-client-platform", "desktop-win"),
        ("x-client-locale", "en_US"),
        ("x-client-timezone-offset", "0"),
    ];
    super::web::get_with_headers(BALANCE_URL, &headers).ok()
}
