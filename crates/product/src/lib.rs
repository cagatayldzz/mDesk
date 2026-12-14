//! The product's name, in one place. Everything that shows or stores the name reads it here; the values come from `product.toml`.

include!(concat!(env!("OUT_DIR"), "/product.rs"));

/// The name of an environment variable the app reads: `<prefix>_<suffix>`.
pub fn env_name(suffix: &str) -> String {
  format!("{ENV_PREFIX}_{suffix}")
}

/// The value of one of the app's environment variables (`env_var("DATA_DIR")` reads `<prefix>_DATA_DIR`).
pub fn env_var(suffix: &str) -> Option<std::ffi::OsString> {
  std::env::var_os(env_name(suffix))
}

/// Where the app keeps its files: `<prefix>_DATA_DIR` when set (for tests and demos), otherwise the Application Support folder.
pub fn data_dir() -> std::path::PathBuf {
  if let Some(directory) = env_var("DATA_DIR") {
    return directory.into();
  }
  let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
  home.join("Library/Application Support").join(NAME)
}

/// The name in lower case, for file names and commands.
pub fn slug() -> String {
  NAME.to_lowercase()
}
