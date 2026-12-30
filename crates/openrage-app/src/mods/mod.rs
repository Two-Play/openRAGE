//! Modding: installing into the mods folder, OIV packages, the change journal, repacking archives and ASI mods.

pub mod asi;
pub mod defragment;
pub mod disk;
pub mod dlc_pack;
pub mod install;
pub mod journal;
pub mod mod_loader;
pub mod new_archive;
pub mod new_map;
pub mod oiv;
pub mod repack;
pub mod transfer;

/// `error` as a message for people, with a hint when the system refused access to a file: the usual
/// causes are a program holding it open and the file's permissions.
pub fn explain_error(error: &anyhow::Error) -> String {
    let denied = error
        .chain()
        .filter_map(|e| e.downcast_ref::<std::io::Error>())
        .any(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
    if !denied {
        return format!("{error:#}");
    }
    let rights = if cfg!(windows) {
        "start OpenRAGE as administrator"
    } else {
        "check the permissions of the file and its folder"
    };
    format!(
        "{error:#}\n\nAccess was refused. Close the game, its launcher and other programs that use its files, \
         and try again. If it still fails, your user may not be allowed to change them: {rights}."
    )
}

#[cfg(test)]
mod explain_tests {
    use anyhow::Context;

    use super::explain_error;

    #[test]
    fn refused_access_gets_a_hint_and_other_errors_do_not() {
        let denied: anyhow::Result<()> = Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into());
        let message = explain_error(&denied.context("writing mods/x64m.rpf").unwrap_err());
        assert!(message.starts_with("writing mods/x64m.rpf: "), "{message}");
        assert!(message.contains("Access was refused"), "{message}");
        assert_eq!(message.contains("as administrator"), cfg!(windows), "{message}");

        // Through an archive's error, as a commit gives it.
        let archive = rage_rpf::RpfError::Io(std::io::ErrorKind::PermissionDenied.into());
        assert!(explain_error(&anyhow::Error::from(archive)).contains("Access was refused"));

        let missing: anyhow::Result<()> = Err(std::io::Error::from(std::io::ErrorKind::NotFound).into());
        let message = explain_error(&missing.context("reading a.oiv").unwrap_err());
        assert!(!message.contains("Access was refused"), "{message}");
    }
}
