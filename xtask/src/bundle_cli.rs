use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const TRIPLES: &[&str] = &[
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-pc-windows-msvc",
    "x86_64-pc-windows-msvc",
];

#[derive(Debug, Default, PartialEq, Eq)]
struct Build<'a> {
    target: Option<&'a str>,
    release: bool,
}

impl<'a> Build<'a> {
    fn parse(args: &'a [String]) -> Result<Self, String> {
        let mut build = Self::default();
        let mut args = args.iter().map(String::as_str);
        while let Some(arg) = args.next() {
            match arg {
                "--target" if build.target.is_none() => {
                    let target = args
                        .next()
                        .filter(|target| TRIPLES.contains(target))
                        .ok_or("Pass a supported macOS or Windows target triple to --target.")?;
                    build.target = Some(target);
                }
                "--release" if !build.release => build.release = true,
                _ => return Err("usage: cargo xtask bundle-cli [--target T] [--release]".into()),
            }
        }
        Ok(build)
    }
}

fn executable(target: &str) -> &'static str {
    if target.ends_with("-windows-msvc") {
        "zephium-cli.exe"
    } else {
        "zephium-cli"
    }
}

fn sidecar_name(target: &str) -> String {
    let suffix = if target.ends_with("-windows-msvc") {
        ".exe"
    } else {
        ""
    };
    format!("zephium-cli-{target}{suffix}")
}

pub fn build(args: &[String]) -> Result<(), String> {
    let options = Build::parse(args)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let host;
    let target = if let Some(target) = options.target {
        target
    } else {
        let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let output = Command::new(rustc)
            .args(["--print", "host-tuple"])
            .current_dir(&root)
            .output()
            .map_err(|error| format!("Could not find the Rust host: {error}"))?;
        if !output.status.success() {
            return Err("Could not find the Rust host. Pass --target explicitly.".into());
        }
        host = String::from_utf8(output.stdout).map_err(|error| error.to_string())?;
        host.trim()
    };
    if !TRIPLES.contains(&target) {
        return Err("The CLI is packaged for macOS and Windows.".into());
    }

    let channel = env::var("ZEPHIUM_CHANNEL").unwrap_or_else(|_| {
        if options.release {
            "stable".into()
        } else {
            "dev".into()
        }
    });
    if !matches!(channel.as_str(), "stable" | "dev") {
        return Err("ZEPHIUM_CHANNEL must be stable or dev.".into());
    }

    let output = Command::new(&cargo)
        .args(["metadata", "--format-version", "1", "--no-deps", "--locked"])
        .current_dir(&root)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
    let target_dir = metadata["target_directory"]
        .as_str()
        .map(PathBuf::from)
        .ok_or("Cargo did not report its target directory.")?;

    let version = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|package| package["name"] == "zephium-native")
        .and_then(|package| package["version"].as_str())
        .ok_or("Cargo did not report the Zephium version.")?;

    let mut command = Command::new(cargo);
    command
        .current_dir(&root)
        .env("ZEPHIUM_CHANNEL", channel)
        .env("ZEPHIUM_CLI_VERSION", version)
        .args([
            "build",
            "--locked",
            "-p",
            "zephium-cli",
            "--bin",
            "zephium-cli",
            "--target",
            target,
        ]);
    if options.release {
        command.arg("--release");
    }
    let status = command.status().map_err(|error| error.to_string())?;
    if !status.success() {
        return Err(format!("The CLI build failed ({status})."));
    }

    let profile = if options.release { "release" } else { "debug" };
    let source = target_dir
        .join(target)
        .join(profile)
        .join(executable(target));
    let output_dir = root.join("packaging/binaries");
    fs::create_dir_all(&output_dir).map_err(|error| error.to_string())?;
    let destination = output_dir.join(sidecar_name(target));
    let mut temporary =
        tempfile::NamedTempFile::new_in(&output_dir).map_err(|error| error.to_string())?;
    let mut binary =
        fs::File::open(&source).map_err(|error| format!("{}: {error}", source.display()))?;
    std::io::copy(&mut binary, &mut temporary).map_err(|error| error.to_string())?;
    let permissions = binary
        .metadata()
        .map_err(|error| error.to_string())?
        .permissions();
    temporary
        .as_file()
        .set_permissions(permissions)
        .map_err(|error| error.to_string())?;
    temporary
        .persist(&destination)
        .map_err(|error| error.to_string())?;
    println!("{}", destination.display());
    Ok(())
}

pub fn check(args: &[String]) -> Result<(), String> {
    let [path] = args else {
        return Err(
            "usage: cargo xtask check-cli-bundle <app bundle or Windows install directory>".into(),
        );
    };
    let path = Path::new(path);
    if path.extension().is_some_and(|extension| extension == "app") {
        let binary = mac_cli(path);
        require_file(&binary)?;
        let status = Command::new("/usr/bin/codesign")
            .args(["-v", "--strict"])
            .arg(&binary)
            .status()
            .map_err(|error| format!("Could not verify signing: {error}"))?;
        if !status.success() {
            return Err(format!(
                "The bundled CLI signature could not be verified ({status})."
            ));
        }
    } else {
        windows_cli(path)?;
    }
    Ok(())
}

fn mac_cli(path: &Path) -> PathBuf {
    path.join("Contents/MacOS/zephium-cli")
}

fn windows_cli(path: &Path) -> Result<(), String> {
    require_file(&path.join("zephium-cli.exe"))?;
    require_file(&path.join("bin/zephium.exe"))
}

fn require_file(path: &Path) -> Result<(), String> {
    fs::symlink_metadata(path)
        .ok()
        .filter(|metadata| metadata.is_file() && metadata.len() > 0)
        .map(|_| ())
        .ok_or_else(|| format!("Missing bundled CLI binary at {}.", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_supported_targets_and_rejects_malformed_flags() {
        let args = |args: &[&str]| {
            args.iter()
                .map(|arg| String::from(*arg))
                .collect::<Vec<_>>()
        };
        assert_eq!(Build::parse(&[]).unwrap(), Build::default());
        let valid = args(&["--release", "--target", "x86_64-pc-windows-msvc"]);
        assert_eq!(
            Build::parse(&valid).unwrap(),
            Build {
                release: true,
                target: Some(TRIPLES[3])
            }
        );
        for invalid in [
            &["--target"][..],
            &["--target", "x86_64-unknown-linux-gnu"],
            &["--release", "--release"],
            &["--debug"],
        ] {
            assert!(Build::parse(&args(invalid)).is_err());
        }
        assert_eq!(sidecar_name(TRIPLES[0]), "zephium-cli-aarch64-apple-darwin");
        assert_eq!(
            sidecar_name(TRIPLES[3]),
            "zephium-cli-x86_64-pc-windows-msvc.exe"
        );
    }

    #[test]
    fn witnesses_require_nonempty_sidecar_at_the_expected_location() {
        let temp = tempfile::tempdir().unwrap();
        let mac = mac_cli(&temp.path().join("Zephium.app"));
        assert!(require_file(&mac).is_err());
        fs::create_dir_all(mac.parent().unwrap()).unwrap();
        fs::write(&mac, b"sidecar").unwrap();
        require_file(&mac).unwrap();

        fs::write(temp.path().join("zephium-cli.exe"), b"sidecar").unwrap();
        assert!(windows_cli(temp.path()).is_err());
        fs::create_dir(temp.path().join("bin")).unwrap();
        fs::write(temp.path().join("bin/zephium.exe"), b"sidecar").unwrap();
        windows_cli(temp.path()).unwrap();
    }
}
