use std::process::Command;

#[test]
fn help_and_version_work_without_a_display() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_tallydesklet"))
            .args(args)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output()
            .unwrap()
    };
    let version = run(&["--version"]);
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8(version.stdout).unwrap().trim(),
        concat!("TallyDesklet ", env!("CARGO_PKG_VERSION"))
    );
    assert!(run(&["--help"]).status.success());
    assert_eq!(run(&["--quit", "--reset-position"]).status.code(), Some(2));
    let missing = run(&["--settings"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("graphical session"));
}
