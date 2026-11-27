//! Permission checks shared by every credential atmux reads from disk.

use std::{fs, os::unix::fs::MetadataExt as _, path::Path};

/// Why a credential file was refused. The caller names the file in its error.
pub(crate) enum Refusal {
    Unreadable,
    Symlink,
    Owner,
    Mode,
}

impl Refusal {
    /// The sentence tail that follows the caller's name for the file.
    pub(crate) fn reason(&self) -> &'static str {
        match self {
            Self::Unreadable => "could not be read",
            Self::Symlink => "is a symlink; refusing to read it",
            Self::Owner => "is not owned by this user",
            Self::Mode => "is group- or world-accessible; run chmod 600 on it",
        }
    }
}

/// Accepts a credential only where no other local user could have planted or
/// read it. Two layouts qualify:
///
/// - a regular file this user owns with no group or other access (`chmod 600`);
/// - a file root projected for this process, which is how a Kubernetes Secret
///   volume arrives: a root-owned symlink to a root-owned file that the group
///   may read (the pod's `fsGroup`) but nobody else can read or write.
///
/// Root can already read and replace anything this process trusts, so a
/// root-owned link or file adds no new party. A link any other user owns is
/// still refused, because that user chose where it points.
pub(crate) fn check(path: &Path) -> Result<(), Refusal> {
    let link = fs::symlink_metadata(path).map_err(|_| Refusal::Unreadable)?;
    let metadata = if link.file_type().is_symlink() {
        if link.uid() != 0 {
            return Err(Refusal::Symlink);
        }
        fs::metadata(path).map_err(|_| Refusal::Unreadable)?
    } else {
        link
    };
    let euid = rustix::process::geteuid().as_raw();
    let mode = metadata.mode();
    if metadata.uid() == euid {
        if mode & 0o077 != 0 {
            return Err(Refusal::Mode);
        }
    } else if metadata.uid() == 0 {
        if mode & 0o027 != 0 {
            return Err(Refusal::Mode);
        }
    } else {
        return Err(Refusal::Owner);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("atmux-credential-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file(dir: &Path, mode: u32) -> std::path::PathBuf {
        let path = dir.join(format!("secret-{mode:o}"));
        fs::write(&path, "token\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        path
    }

    #[test]
    fn a_private_file_owned_by_this_user_is_accepted() {
        let dir = scratch("private");
        assert!(check(&file(&dir, 0o600)).is_ok());
        assert!(check(&file(&dir, 0o400)).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn group_or_world_access_and_user_symlinks_are_refused() {
        let dir = scratch("refused");
        assert!(matches!(check(&file(&dir, 0o640)), Err(Refusal::Mode)));
        assert!(matches!(check(&file(&dir, 0o604)), Err(Refusal::Mode)));
        // A link this (non-root) user made is one any local user could make.
        if rustix::process::geteuid().as_raw() != 0 {
            let target = file(&dir, 0o600);
            let link = dir.join("link");
            symlink(&target, &link).unwrap();
            assert!(matches!(check(&link), Err(Refusal::Symlink)));
        }
        assert!(matches!(
            check(&dir.join("missing")),
            Err(Refusal::Unreadable)
        ));
        fs::remove_dir_all(dir).unwrap();
    }
}
