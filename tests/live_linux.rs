//! Include isolated native desktop sessions in the Linux coverage gate.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires Docker and the agent-snip-live test image"]
fn desktop_sessions() {
    use std::{env, fs, os::unix::fs::PermissionsExt, path::Path, process::Command};
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/live");
    for session in ["x11", "wayland"] {
        let mut docker = Command::new("docker");
        docker.args([
            "run",
            "--rm",
            "--network",
            "none",
            "--volume",
            &format!(
                "{}:/usr/local/bin/agent-snip:ro",
                env!("CARGO_BIN_EXE_agent-snip")
            ),
            "--volume",
            &format!("{}:/tests:ro", tests.display()),
        ]);
        let profiles = tempfile::tempdir().unwrap();
        let profile = env::var_os("LLVM_PROFILE_FILE");
        if profile.is_some() {
            // The container's unprivileged user may have a different UID than the CI runner.
            fs::set_permissions(profiles.path(), fs::Permissions::from_mode(0o777)).unwrap();
            docker.args([
                "--volume",
                &format!("{}:/profiles", profiles.path().display()),
                "--env",
                "LLVM_PROFILE_FILE=/profiles/capture-%p-%m.profraw",
            ]);
        }
        assert!(
            docker
                .args(["agent-snip-live", "sh", "/tests/session.sh", session])
                .status()
                .unwrap()
                .success()
        );
        if let Some(profile) = profile {
            let dest = Path::new(&profile).parent().unwrap();
            for entry in fs::read_dir(profiles.path()).unwrap() {
                let entry = entry.unwrap();
                fs::copy(
                    entry.path(),
                    dest.join(format!("{session}-{}", entry.file_name().to_string_lossy())),
                )
                .unwrap();
            }
        }
    }
}
