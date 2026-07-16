use std::{
    borrow::Cow,
    env,
    ffi::OsStr,
    path::{self, Path},
};

use is_executable::IsExecutable as _;
use itertools::Itertools as _;

pub fn file_exists_and_is_executable(path: &Path) -> bool {
    // We need to check that the file exists, as the `is_executable` crate doesn't validate this on
    // Windows.
    if !path.is_file() {
        return false;
    }
    #[cfg(windows)]
    if path
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            ["com", "exe", "bat", "cmd"]
                .iter()
                .any(|candidate| extension.eq_ignore_ascii_case(candidate))
        })
    {
        return true;
    }
    path.is_executable()
}

/// Resolves `command` into an executable path, matching the shell's search behavior.
/// If the command contains a path separator, it should resolve to an executable
/// file. Otherwise, it should exist in the process's `PATH`.
///
/// Callers that need to resolve against a different PATH (e.g. one
/// captured from the user's interactive login shell) should use
/// [`resolve_executable_in_path`] directly.
pub fn resolve_executable(command: &str) -> Option<Cow<'_, Path>> {
    let path_var = env::var_os("PATH").unwrap_or_default();
    resolve_executable_in_path(command, &path_var)
}

/// Like [`resolve_executable`], but resolves PATH-based lookups against
/// the given `path_env` instead of the process's own `PATH`.
///
/// Intended for callers that have a specific PATH to search (e.g. one
/// captured from the user's interactive login shell, matching how
/// MCP/LSP find binaries). Callers that want the process's PATH should
/// use [`resolve_executable`] instead.
pub fn resolve_executable_in_path<'a>(command: &'a str, path_env: &OsStr) -> Option<Cow<'a, Path>> {
    if command.contains(path::MAIN_SEPARATOR) {
        let path = Path::new(command);
        return file_exists_and_is_executable(path).then_some(Cow::Borrowed(path));
    }
    for path_dir in env::split_paths(path_env).unique() {
        for candidate in executable_candidates(&path_dir, command) {
            if file_exists_and_is_executable(&candidate) {
                return Some(Cow::Owned(candidate));
            }
        }
    }
    None
}

fn executable_candidates(path_dir: &Path, command: &str) -> Vec<std::path::PathBuf> {
    let candidate = path_dir.join(command);
    #[cfg(not(windows))]
    return vec![candidate];

    #[cfg(windows)]
    {
        if candidate.extension().is_some() {
            return vec![candidate];
        }
        let extensions = env::var_os("PATHEXT")
            .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into());
        std::iter::once(candidate.clone())
            .chain(
                extensions
                    .to_string_lossy()
                    .split(';')
                    .filter(|extension| !extension.is_empty())
                    .map(|extension| path_dir.join(format!("{command}{extension}"))),
            )
            .collect()
    }
}

#[cfg(test)]
#[path = "path_test.rs"]
mod tests;
