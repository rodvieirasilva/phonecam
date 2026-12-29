use std::process::Command;

fn main() {
    if let Ok(head) = std::fs::read_to_string(".git/HEAD") {
        println!("cargo:rerun-if-changed=.git/HEAD");
        if let Some(ref_path) = head.trim().strip_prefix("ref: ") {
            let full_ref = format!(".git/{ref_path}");
            if std::path::Path::new(&full_ref).exists() {
                println!("cargo:rerun-if-changed={full_ref}");
            }
            if std::path::Path::new(".git/packed-refs").exists() {
                println!("cargo:rerun-if-changed=.git/packed-refs");
            }
        }
    }

    let git_sha = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());

    let build_timestamp = std::env::var("PHONECAM_BUILD_TIMESTAMP")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            Command::new("date")
                .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "unknown".to_string());

    println!("cargo:rustc-env=PHONECAM_GIT_SHA={git_sha}");
    println!("cargo:rustc-env=PHONECAM_BUILD_TIMESTAMP={build_timestamp}");
    println!("cargo:rustc-env=PHONECAM_REPO_URL=https://github.com/rodvieirasilva/phonecam");
}
