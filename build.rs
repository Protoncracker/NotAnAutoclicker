use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const BINARY_NAME: &str = "naac";
const ICON_RESOURCE_ID: u16 = 101;
const AUTHOR_ICON_RESOURCE_ID: u16 = 102;

fn main() {
    if let Err(error) = build_resources() {
        eprintln!("NotAnAutoclicker Windows resource build failed: {error}");
        std::process::exit(1);
    }
}

fn build_resources() -> Result<(), String> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=RC");
    println!("cargo:rerun-if-env-changed=WINDRES");
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");
    println!("cargo:rerun-if-env-changed=WindowsSDKVersion");

    let manifest_dir = required_path("CARGO_MANIFEST_DIR")?;
    let icon = manifest_dir.join("resources/notanautoclicker.ico");
    let author_icon = manifest_dir.join("resources/protoncracker-pfp.ico");
    let manifest = manifest_dir.join("resources/notanautoclicker.manifest");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed={}", author_icon.display());
    println!("cargo:rerun-if-changed={}", manifest.display());

    let target_os = required_env("CARGO_CFG_TARGET_OS")?;
    if target_os != "windows" {
        return Ok(());
    }

    require_file(&icon, "multi-frame application icon")?;
    require_file(&author_icon, "author avatar icon")?;
    require_file(&manifest, "application manifest")?;
    let version_text = required_env("CARGO_PKG_VERSION")?;
    let version = Version::parse(&version_text)?;
    let out_dir = required_path("OUT_DIR")?;
    let rc_file = out_dir.join("notanautoclicker.rc");
    fs::write(
        &rc_file,
        render_rc(&version, &icon, &author_icon, &manifest),
    )
    .map_err(|error| format!("write {}: {error}", rc_file.display()))?;

    let target = required_env("TARGET")?;
    let host = required_env("HOST")?;
    let target_environment = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let compiler = discover_compiler(&target, &host, &target_environment)?;
    let object = compiler.compile(&rc_file, &out_dir)?;
    println!(
        "cargo:rustc-link-arg-bin={BINARY_NAME}={}",
        object.display()
    );
    Ok(())
}

fn required_env(name: &str) -> Result<String, String> {
    env::var(name)
        .map_err(|error| format!("Cargo did not provide {name}: {error}"))
        .and_then(|value| {
            if value.trim().is_empty() {
                Err(format!("Cargo provided an empty {name}"))
            } else {
                Ok(value)
            }
        })
}

fn required_path(name: &str) -> Result<PathBuf, String> {
    required_env(name).map(PathBuf::from)
}

fn require_file(path: &Path, purpose: &str) -> Result<(), String> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() && metadata.len() > 0 => Ok(()),
        Ok(_) => Err(format!(
            "{purpose} is not a non-empty file: {}",
            path.display()
        )),
        Err(error) => Err(format!("inspect {purpose} {}: {error}", path.display())),
    }
}

#[derive(Clone, Debug)]
struct Version {
    text: String,
    major: u16,
    minor: u16,
    patch: u16,
}

impl Version {
    fn parse(text: &str) -> Result<Self, String> {
        if !text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
        {
            return Err(format!(
                "package version {text:?} contains an RC-unsafe character"
            ));
        }
        let numeric = text.split(['-', '+']).next().unwrap_or(text);
        let parts: Vec<_> = numeric.split('.').collect();
        if parts.len() != 3 {
            return Err(format!(
                "package version {text:?} must have major.minor.patch"
            ));
        }
        let parse_part = |name: &str, value: &str| {
            value
                .parse::<u16>()
                .map_err(|_| format!("package version {name} {value:?} is not a 16-bit integer"))
        };
        Ok(Self {
            text: text.to_string(),
            major: parse_part("major", parts[0])?,
            minor: parse_part("minor", parts[1])?,
            patch: parse_part("patch", parts[2])?,
        })
    }
}

fn rc_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .replace('"', "\"\"")
}

fn render_rc(version: &Version, icon: &Path, author_icon: &Path, manifest: &Path) -> String {
    format!(
        r#"#define IDI_APP_ICON {ICON_RESOURCE_ID}
#define IDI_AUTHOR_ICON {AUTHOR_ICON_RESOURCE_ID}
#define RT_MANIFEST 24

IDI_APP_ICON ICON "{}"
IDI_AUTHOR_ICON ICON "{}"
1 RT_MANIFEST "{}"

1 VERSIONINFO
 FILEVERSION {},{},{},0
 PRODUCTVERSION {},{},{},0
 FILEFLAGSMASK 0x3fL
#ifdef _DEBUG
 FILEFLAGS 0x1L
#else
 FILEFLAGS 0x0L
#endif
 FILEOS 0x40004L
 FILETYPE 0x1L
 FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "protoncracker\0"
            VALUE "FileDescription", "NotAnAutoclicker\0"
            VALUE "FileVersion", "{}\0"
            VALUE "InternalName", "naac\0"
            VALUE "LegalCopyright", "Copyright (c) 2026 protoncracker\0"
            VALUE "OriginalFilename", "naac.exe\0"
            VALUE "ProductName", "NotAnAutoclicker\0"
            VALUE "ProductVersion", "{}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#,
        rc_path(icon),
        rc_path(author_icon),
        rc_path(manifest),
        version.major,
        version.minor,
        version.patch,
        version.major,
        version.minor,
        version.patch,
        version.text,
        version.text,
    )
}

#[derive(Clone, Copy, Debug)]
enum CompilerKind {
    Rc,
    Windres,
}

#[derive(Debug)]
struct ResourceCompiler {
    program: PathBuf,
    kind: CompilerKind,
    source: &'static str,
}

impl ResourceCompiler {
    fn compile(&self, rc_file: &Path, out_dir: &Path) -> Result<PathBuf, String> {
        let output_file = match self.kind {
            CompilerKind::Rc => out_dir.join("notanautoclicker.res"),
            CompilerKind::Windres => out_dir.join("notanautoclicker-resource.o"),
        };
        let mut command = Command::new(&self.program);
        match self.kind {
            CompilerKind::Rc => {
                command.arg("/nologo");
                command.arg(format!("/fo{}", output_file.display()));
                command.arg(rc_file);
            }
            CompilerKind::Windres => {
                command.arg(rc_file);
                command.args(["--input-format=rc", "--output-format=coff", "-o"]);
                command.arg(&output_file);
            }
        }
        let output = command.output().map_err(|error| {
            format!(
                "launch {} resource compiler {}: {error}",
                self.source,
                self.program.display()
            )
        })?;
        ensure_success(&output, &self.program, self.source)?;
        require_file(&output_file, "compiled Windows resource object")?;
        Ok(output_file)
    }
}

fn ensure_success(output: &Output, program: &Path, source: &str) -> Result<(), String> {
    if output.status.success() {
        return Ok(());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(format!(
        "{source} resource compiler {} exited with {}\nstdout:\n{}\nstderr:\n{}",
        program.display(),
        output.status,
        stdout.trim(),
        stderr.trim()
    ))
}

fn discover_compiler(
    target: &str,
    host: &str,
    target_environment: &str,
) -> Result<ResourceCompiler, String> {
    if let Some(compiler) = compiler_from_env("RC", CompilerKind::Rc)? {
        return Ok(compiler);
    }
    if let Some(compiler) = compiler_from_env("WINDRES", CompilerKind::Windres)? {
        return Ok(compiler);
    }

    let target_prefix = gnu_windres_prefix(target);
    if target_environment == "gnu" {
        if let Some(prefix) = target_prefix {
            if let Some(program) = find_executable(&format!("{prefix}-windres")) {
                return Ok(ResourceCompiler {
                    program,
                    kind: CompilerKind::Windres,
                    source: "target-prefixed PATH",
                });
            }
        }
        if let Some(program) = find_executable("windres") {
            return Ok(ResourceCompiler {
                program,
                kind: CompilerKind::Windres,
                source: "PATH",
            });
        }
    }

    for name in ["rc", "llvm-rc"] {
        if let Some(program) = find_executable(name) {
            return Ok(ResourceCompiler {
                program,
                kind: CompilerKind::Rc,
                source: "PATH",
            });
        }
    }
    if let Some(program) = find_windows_sdk_rc(host) {
        return Ok(ResourceCompiler {
            program,
            kind: CompilerKind::Rc,
            source: "Windows SDK",
        });
    }

    if target_environment != "gnu" {
        if let Some(prefix) = target_prefix {
            if let Some(program) = find_executable(&format!("{prefix}-windres")) {
                return Ok(ResourceCompiler {
                    program,
                    kind: CompilerKind::Windres,
                    source: "target-prefixed PATH",
                });
            }
        }
        if let Some(program) = find_executable("windres") {
            return Ok(ResourceCompiler {
                program,
                kind: CompilerKind::Windres,
                source: "PATH",
            });
        }
    }

    Err(format!(
        "no Windows resource compiler was found for target {target}. Set RC to rc.exe/llvm-rc, set WINDRES to GNU windres, install the Windows SDK matching host {host}, or install a target-prefixed MinGW windres on PATH"
    ))
}

fn compiler_from_env(
    variable: &'static str,
    default_kind: CompilerKind,
) -> Result<Option<ResourceCompiler>, String> {
    let Some(value) = env::var_os(variable) else {
        return Ok(None);
    };
    if value.is_empty() {
        return Err(format!("{variable} is set but empty"));
    }
    let requested = PathBuf::from(&value);
    let program = if requested.components().count() > 1 || requested.is_absolute() {
        requested
    } else {
        find_executable(&value.to_string_lossy()).unwrap_or(requested)
    };
    require_file(&program, &format!("resource compiler from {variable}"))?;
    let file_name = program
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let kind = if file_name.contains("windres") {
        CompilerKind::Windres
    } else {
        default_kind
    };
    Ok(Some(ResourceCompiler {
        program,
        kind,
        source: variable,
    }))
}

fn find_executable(name: &str) -> Option<PathBuf> {
    let requested = Path::new(name);
    if requested.is_file() {
        return Some(requested.to_path_buf());
    }
    let path = env::var_os("PATH")?;
    let has_extension = requested.extension().is_some();
    for directory in env::split_paths(&path) {
        let candidate = directory.join(requested);
        if candidate.is_file() {
            return Some(candidate);
        }
        if cfg!(windows) && !has_extension {
            let candidate = directory.join(format!("{name}.exe"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn gnu_windres_prefix(target: &str) -> Option<&'static str> {
    match target.split('-').next()? {
        "x86_64" => Some("x86_64-w64-mingw32"),
        "i686" | "i586" => Some("i686-w64-mingw32"),
        "aarch64" => Some("aarch64-w64-mingw32"),
        "armv7" => Some("armv7-w64-mingw32"),
        _ => None,
    }
}

fn find_windows_sdk_rc(host: &str) -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let architecture = match host.split('-').next().unwrap_or_default() {
        "x86_64" => "x64",
        "i686" | "i586" => "x86",
        "aarch64" => "arm64",
        _ => return None,
    };
    let mut roots = BTreeSet::new();
    if let Some(directory) = env::var_os("WindowsSdkDir") {
        roots.insert(PathBuf::from(directory).join("bin"));
    }
    if let Some(program_files) = env::var_os("ProgramFiles(x86)") {
        roots.insert(PathBuf::from(program_files).join("Windows Kits/10/bin"));
    }

    let requested_version = env::var_os("WindowsSDKVersion")
        .map(PathBuf::from)
        .and_then(|path| path.file_name().map(OsString::from));
    for root in roots {
        if let Some(version) = &requested_version {
            let candidate = root.join(version).join(architecture).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let direct = root.join(architecture).join("rc.exe");
        if direct.is_file() {
            return Some(direct);
        }
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        let mut versions: Vec<_> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path())
            .collect();
        versions.sort_by(|left, right| right.file_name().cmp(&left.file_name()));
        for version in versions {
            let candidate = version.join(architecture).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
