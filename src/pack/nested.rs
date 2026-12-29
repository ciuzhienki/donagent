//! Clears away the repositories that a run left among its files.
use std::{
    fs::{self, Permissions},
    os::unix::fs::PermissionsExt as _,
    path::Path,
};

use anyhow::{Context as _, Result};

/// Removes everything called `.git`, at any depth. In the place of a submodule, Git starts itself once more and obeys the settings of the repository that it finds there, which can name commands. So nothing of that kind may be left when Git reads the files of an agent.
pub fn clear(files: &Path) -> Result<()> {
    let mut left = vec![files.to_owned()];
    while let Some(directory) = left.pop() {
        let place = || format!("cannot look into {}", directory.display());
        // Git can enter a directory whose names nobody may list.
        let mode = fs::symlink_metadata(&directory)
            .with_context(place)?
            .permissions()
            .mode();
        if mode & 0o700 != 0o700 {
            fs::set_permissions(&directory, Permissions::from_mode(mode | 0o700))
                .with_context(place)?;
        }
        for entry in fs::read_dir(&directory).with_context(place)? {
            let entry = entry.with_context(place)?;
            // This is the type of a link itself, not of what it leads to.
            let inner = entry.file_type().with_context(place)?.is_dir();
            if entry.file_name() != ".git" {
                if inner {
                    left.push(entry.path());
                }
            } else if inner {
                fs::remove_dir_all(entry.path()).with_context(place)?;
            } else {
                fs::remove_file(entry.path()).with_context(place)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn no_repository_is_left_at_any_depth() -> Result<()> {
        let home = tempfile::tempdir()?;
        let (files, outside) = (home.path().join("files"), home.path().join("outside"));
        for name in ["a/.git/x", "b/c/.git", "closed/.git"] {
            fs::create_dir_all(files.join(name))?;
        }
        fs::create_dir_all(outside.join(".git"))?;
        fs::write(files.join("a/.gitignore"), "x\n")?;
        // A file can lead to a repository too, and so can a link.
        fs::write(files.join(".git"), "gitdir: a\n")?;
        fs::create_dir(files.join("d"))?;
        symlink(&outside, files.join("d/.git"))?;
        symlink(&outside, files.join("e"))?;
        let closed = files.join("closed");
        fs::set_permissions(&closed, Permissions::from_mode(0o100))?;

        clear(&files)?;
        for name in [".git", "a/.git", "b/c/.git", "closed/.git", "d/.git"] {
            assert!(files.join(name).symlink_metadata().is_err(), "{name}");
        }
        assert!(files.join("a/.gitignore").exists() && files.join("b/c").exists());
        // What a link leads to is not among the files.
        assert!(files.join("e").is_symlink() && outside.join(".git").exists());
        Ok(())
    }
}
