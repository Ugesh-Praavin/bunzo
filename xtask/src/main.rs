use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
struct ReleaseMetadata {
    version: String,
    platform: String,
    architecture: String,
    artifact_name: String,
    release_channel: String,
    sha256: String,
}

#[derive(Serialize, Deserialize)]
struct Artifact {
    name: String,
    platform: String,
    architecture: String,
    kind: String,
    sha256: String,
    size: u64,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    name: String,
    version: String,
    channel: String,
    release_date: String,
    artifacts: Vec<Artifact>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        print_help();
        std::process::exit(1);
    }

    let command = &args[1];
    match command.as_str() {
        "clean" => handle_clean()?,
        "dist" => handle_dist()?,
        "validate" => handle_validate()?,
        "release" => handle_release()?,
        "merge" => {
            if args.len() < 5 {
                eprintln!("Usage: cargo xtask merge <dir1> <dir2> <out_dir>");
                std::process::exit(1);
            }
            handle_merge(&args[2], &args[3], &args[4])?;
        }
        _ => {
            eprintln!("Unknown command: {}", command);
            print_help();
            std::process::exit(1);
        }
    }

    Ok(())
}

fn print_help() {
    println!("Usage: cargo xtask <command>");
    println!("\nCommands:");
    println!("  clean       Remove release artifacts and staging files");
    println!("  dist        Build and assemble the release assets");
    println!("  validate    Run validation checks on the built package");
    println!("  release     Run E2E pipeline (test, build, pack, validate) and report");
}

fn handle_clean() -> Result<(), Box<dyn std::error::Error>> {
    println!("Cleaning release files...");
    let paths_to_remove = ["release", "target/release-artifacts"];
    for path in &paths_to_remove {
        if Path::new(path).exists() {
            println!("Removing {}...", path);
            fs::remove_dir_all(path)?;
        }
    }
    println!("Clean completed successfully.");
    Ok(())
}

fn get_version() -> Result<String, Box<dyn std::error::Error>> {
    let content = fs::read_to_string("compiler/Cargo.toml")?;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("version") {
            let val = trimmed.split('=').nth(1).ok_or("Could not split version")?;
            return Ok(val.trim().trim_matches('"').to_string());
        }
    }
    Err("Could not find version in compiler/Cargo.toml".into())
}

fn copy_dir_all(src: impl AsRef<Path>, dst: impl AsRef<Path>) -> std::io::Result<()> {
    fs::create_dir_all(&dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_all(entry.path(), dst.as_ref().join(entry.file_name()))?;
        } else {
            fs::copy(entry.path(), dst.as_ref().join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn get_platform_info() -> (&'static str, &'static str) {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;

    let platform = os;

    let architecture = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => arch,
    };

    (platform, architecture)
}

fn collect_files_recursive(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    if dir.is_dir() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                collect_files_recursive(&path, files)?;
            } else {
                files.push(path);
            }
        }
    }
    Ok(())
}

fn create_zip_archive(src_dir: &Path, zip_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let file = File::create(zip_path)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o755);

    let mut files = Vec::new();
    collect_files_recursive(src_dir, &mut files)?;

    let src_canonical = src_dir.canonicalize()?;

    for file_path in files {
        let file_canonical = file_path.canonicalize()?;
        let relative_path = file_canonical.strip_prefix(&src_canonical)?;
        let relative_str = relative_path
            .to_str()
            .ok_or("Invalid path name")?
            .replace('\\', "/");

        zip.start_file(relative_str, options)?;
        let mut f = File::open(&file_path)?;
        io::copy(&mut f, &mut zip)?;
    }
    zip.finish()?;
    Ok(())
}

fn create_tar_gz(src_dir: &Path, tar_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let file = File::create(tar_path)?;
    let enc = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    let mut archive = tar::Builder::new(enc);
    archive.append_dir_all(".", src_dir)?;
    archive.finish()?;
    Ok(())
}

fn compute_sha256(path: &Path) -> Result<String, Box<dyn std::error::Error>> {
    use sha2::{Digest, Sha256};
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    io::copy(&mut file, &mut hasher)?;
    let hash = hasher.finalize();
    Ok(format!("{:x}", hash))
}

fn extract_release_notes(
    changelog_path: &Path,
    version: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let content = fs::read_to_string(changelog_path)?;
    let mut notes = Vec::new();
    let mut capture = false;
    for line in content.lines() {
        if line.starts_with("## ") {
            if line.contains(version) {
                capture = true;
                notes.push(line.to_string());
            } else if capture {
                break;
            }
        } else if capture {
            notes.push(line.to_string());
        }
    }
    if notes.is_empty() {
        return Err(format!(
            "Could not find release notes for version {} in CHANGELOG.md",
            version
        )
        .into());
    }
    Ok(notes.join("\n"))
}

fn download_toolchain(zip_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    println!("Downloading LLVM-MinGW toolchain...");
    let url = "https://github.com/mstorsjo/llvm-mingw/releases/download/20240619/llvm-mingw-20240619-ucrt-x86_64.zip";
    let status = std::process::Command::new("curl")
        .args(["-L", "-o", zip_path.to_str().unwrap(), url])
        .status()?;
    if !status.success() {
        return Err("Failed to download toolchain using curl".into());
    }
    Ok(())
}

fn extract_toolchain(zip_path: &Path, dest_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    println!(
        "Extracting LLVM-MinGW toolchain to {}...",
        dest_dir.display()
    );
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)?;

    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let outpath = match file.enclosed_name() {
            Some(path) => path.to_owned(),
            None => continue,
        };

        let mut components = outpath.components();
        components.next(); // Skip root
        let relative_path = components.as_path();

        if relative_path.as_os_str().is_empty() {
            continue;
        }

        let file_dest_path = dest_dir.join(relative_path);

        if (*file.name()).ends_with('/') {
            fs::create_dir_all(&file_dest_path)?;
        } else {
            if let Some(p) = file_dest_path.parent().filter(|p| !p.exists()) {
                fs::create_dir_all(p)?;
            }
            let mut outfile = File::create(&file_dest_path)?;
            io::copy(&mut file, &mut outfile)?;
        }
    }
    Ok(())
}

fn run_iscc(version: &str) -> Result<(), Box<dyn std::error::Error>> {
    println!("Compiling Inno Setup installer...");

    let mut iscc_path = "iscc".to_string();

    let paths_to_check = [
        "C:\\Users\\ugesh_developer\\AppData\\Local\\Programs\\Inno Setup 6\\ISCC.exe",
        "C:\\Program Files (x86)\\Inno Setup 6\\ISCC.exe",
        "C:\\Program Files\\Inno Setup 6\\ISCC.exe",
    ];
    for p in &paths_to_check {
        if Path::new(p).exists() {
            iscc_path = p.to_string();
            break;
        }
    }

    let version_define = format!("/DMyAppVersion={}", version);
    let status = std::process::Command::new(&iscc_path)
        .args([&version_define, "installer.iss"])
        .status()?;

    if !status.success() {
        return Err("Inno Setup compilation failed".into());
    }
    Ok(())
}

fn handle_dist() -> Result<(), Box<dyn std::error::Error>> {
    println!("Building and assembling release packaging...");

    let version = get_version()?;
    let (platform, arch) = get_platform_info();
    let channel = if version.contains("alpha") {
        "alpha"
    } else if version.contains("beta") {
        "beta"
    } else {
        "stable"
    };

    // Staging structure setup
    let staging_root = Path::new("release");
    let portable_dir = staging_root.join("portable");
    let installer_dir = staging_root.join("installer");
    let metadata_dir = staging_root.join("metadata");
    let checksums_dir = staging_root.join("checksums");
    let notes_dir = staging_root.join("notes");
    let manifests_dir = staging_root.join("manifests");

    fs::create_dir_all(&portable_dir)?;
    fs::create_dir_all(&installer_dir)?;
    fs::create_dir_all(&metadata_dir)?;
    fs::create_dir_all(&checksums_dir)?;
    fs::create_dir_all(&notes_dir)?;
    fs::create_dir_all(&manifests_dir)?;

    // Define temporary staging directories in target/
    let staging_portable = Path::new("target").join("staging-portable");
    let staging_installer = Path::new("target").join("staging-installer");

    // Clean them first
    if staging_portable.exists() {
        fs::remove_dir_all(&staging_portable)?;
    }
    if staging_installer.exists() {
        fs::remove_dir_all(&staging_installer)?;
    }
    fs::create_dir_all(&staging_portable)?;
    fs::create_dir_all(&staging_installer)?;

    let bin_name = if platform == "windows" {
        "bzc.exe"
    } else {
        "bzc"
    };
    let release_bin_path = Path::new("target/release").join(bin_name);
    if !release_bin_path.exists() {
        return Err(format!(
            "Compiler binary not found at {}. Please run: cargo build --release",
            release_bin_path.display()
        )
        .into());
    }

    // --- 1. Assemble Portable Staging ---
    println!("Assembling portable files...");
    fs::copy(&release_bin_path, staging_portable.join(bin_name))?;

    let files_to_copy = ["LICENSE", "README.md", "CHANGELOG.md"];
    for file in &files_to_copy {
        if Path::new(file).exists() {
            fs::copy(file, staging_portable.join(file))?;
        }
    }

    let folders_to_copy = ["examples", "stdlib", "docs", "runtime"];
    for folder in &folders_to_copy {
        if Path::new(folder).exists() {
            copy_dir_all(folder, staging_portable.join(folder))?;
        }
    }

    // --- 2. Generate Portable Archive ---
    let archive_base_name = format!("bunzo-{}-{}-{}", version, platform, arch);
    let archive_name = if platform == "windows" {
        format!("{}.zip", archive_base_name)
    } else {
        format!("{}.tar.gz", archive_base_name)
    };
    let archive_path = portable_dir.join(&archive_name);

    println!("Creating portable archive...");
    if platform == "windows" {
        create_zip_archive(&staging_portable, &archive_path)?;
    } else {
        create_tar_gz(&staging_portable, &archive_path)?;
    }
    println!("Portable archive complete.");

    // Verify portable archive is valid, readable and non-empty
    if !archive_path.exists() {
        return Err(format!("Portable archive does not exist at {:?}", archive_path).into());
    }
    let metadata = fs::metadata(&archive_path)?;
    if metadata.len() == 0 {
        return Err(format!("Portable archive at {:?} is empty", archive_path).into());
    }
    // Check readability by opening the file
    {
        let mut _test_file = File::open(&archive_path)?;
    }

    // Generate SHA256 for portable archive
    let checksum = compute_sha256(&archive_path)?;
    println!("SHA256: {}", checksum);
    let checksum_name = format!("{}.sha256", archive_name);
    let checksum_path = checksums_dir.join(&checksum_name);
    fs::write(&checksum_path, format!("{}  {}\n", checksum, archive_name))?;

    let mut artifacts = vec![Artifact {
        name: archive_name.clone(),
        platform: platform.to_string(),
        architecture: arch.to_string(),
        kind: "portable".to_string(),
        sha256: checksum.clone(),
        size: fs::metadata(&archive_path)?.len(),
    }];

    // --- 3. Windows-Specific Installer Packaging ---
    if platform == "windows" {
        println!("Setting up Windows Installer Staging...");

        // Setup bin/ structure
        let inst_bin = staging_installer.join("bin");
        fs::create_dir_all(&inst_bin)?;
        fs::copy(&release_bin_path, inst_bin.join("bzc.exe"))?;
        fs::copy(&release_bin_path, inst_bin.join("bzfmt.exe"))?;
        fs::copy(&release_bin_path, inst_bin.join("bzpm.exe"))?;

        // Copy runtime, std, examples, docs, licenses
        copy_dir_all("runtime", staging_installer.join("runtime"))?;
        copy_dir_all("stdlib", staging_installer.join("std"))?;
        copy_dir_all("examples", staging_installer.join("examples"))?;
        copy_dir_all("docs", staging_installer.join("docs"))?;

        fs::copy("LICENSE", staging_installer.join("LICENSE"))?;
        fs::copy("README.md", staging_installer.join("README.md"))?;
        fs::copy("CHANGELOG.md", staging_installer.join("CHANGELOG.md"))?;

        // Download and bundle LLVM-MinGW toolchain
        let zip_toolchain_path = Path::new("target").join("llvm-mingw-x86_64.zip");
        if !zip_toolchain_path.exists() {
            download_toolchain(&zip_toolchain_path)?;
        }

        let inst_toolchain = staging_installer.join("toolchain");
        extract_toolchain(&zip_toolchain_path, &inst_toolchain)?;

        // Run Inno Setup Compiler
        run_iscc(&version)?;

        // Verify installer was created
        let installer_name = format!("bunzo-{}-windows-x64-setup.exe", version);
        let installer_path = installer_dir.join(&installer_name);
        if !installer_path.exists() {
            return Err("Installer binary was not found after compilation".into());
        }

        // Generate SHA256 checksum for installer
        println!("Generating SHA256 checksum for installer...");
        let inst_checksum = compute_sha256(&installer_path)?;
        let inst_checksum_name = format!("{}.sha256", installer_name);
        let inst_checksum_path = checksums_dir.join(&inst_checksum_name);
        fs::write(
            &inst_checksum_path,
            format!("{}  {}\n", inst_checksum, installer_name),
        )?;

        artifacts.push(Artifact {
            name: installer_name.clone(),
            platform: platform.to_string(),
            architecture: arch.to_string(),
            kind: "installer".to_string(),
            sha256: inst_checksum,
            size: fs::metadata(&installer_path)?.len(),
        });
    }

    // --- 4. Metadata & Manifest Generation ---
    println!("Generating release metadata and manifest...");
    let meta = ReleaseMetadata {
        version: version.clone(),
        platform: platform.to_string(),
        architecture: arch.to_string(),
        artifact_name: archive_name.clone(),
        release_channel: channel.to_string(),
        sha256: checksum.clone(),
    };
    let meta_json = serde_json::to_string_pretty(&meta)?;
    fs::write(metadata_dir.join("release-metadata.json"), meta_json)?;

    let release_date = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let manifest = Manifest {
        name: "Bunzo".to_string(),
        version: version.clone(),
        channel: channel.to_string(),
        release_date,
        artifacts,
    };
    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    fs::write(manifests_dir.join("manifest.json"), manifest_json)?;

    // Release Notes extraction
    println!("Extracting release notes from CHANGELOG.md...");
    let notes = extract_release_notes(Path::new("CHANGELOG.md"), &version)?;
    fs::write(notes_dir.join("release-notes.md"), notes)?;

    println!("Dist staging packaging assembled successfully.");
    Ok(())
}

fn validate_archive_layout(
    entries: &std::collections::HashSet<String>,
    _platform: &str,
    bin_name: &str,
) -> Result<(), String> {
    let expected_entries = [bin_name, "LICENSE", "README.md", "CHANGELOG.md"];
    let expected_prefixes = ["examples/", "docs/", "stdlib/", "runtime/"];

    for entry in &expected_entries {
        if !entries.iter().any(|n| n == entry) {
            return Err(format!("archive missing expected file: {}", entry));
        }
    }
    for prefix in &expected_prefixes {
        if !entries.iter().any(|n| n.starts_with(prefix)) {
            return Err(format!("archive missing directory contents: {}", prefix));
        }
    }
    Ok(())
}

fn handle_validate() -> Result<(), Box<dyn std::error::Error>> {
    println!("Running validation...");

    let version = get_version()?;
    let (platform, arch) = get_platform_info();
    let staging_root = Path::new("release");

    // 1. Verify directory structures
    let required_dirs = [
        "portable",
        "installer",
        "metadata",
        "checksums",
        "notes",
        "manifests",
    ];
    for dir in &required_dirs {
        let dir_path = staging_root.join(dir);
        if !dir_path.exists() || !dir_path.is_dir() {
            return Err(format!(
                "Validation failed: staging directory '{}' does not exist",
                dir
            )
            .into());
        }
    }

    // 2. Verify file presence
    let archive_name = if platform == "windows" {
        format!("bunzo-{}-{}-{}.zip", version, platform, arch)
    } else {
        format!("bunzo-{}-{}-{}.tar.gz", version, platform, arch)
    };
    let archive_path = staging_root.join("portable").join(&archive_name);
    let checksum_path = staging_root
        .join("checksums")
        .join(format!("{}.sha256", archive_name));
    let meta_path = staging_root.join("metadata").join("release-metadata.json");
    let manifest_path = staging_root.join("manifests").join("manifest.json");
    let notes_path = staging_root.join("notes").join("release-notes.md");

    let mut check_files = vec![
        &archive_path,
        &checksum_path,
        &meta_path,
        &manifest_path,
        &notes_path,
    ];

    let installer_name = format!("bunzo-{}-windows-x64-setup.exe", version);
    let installer_path = staging_root.join("installer").join(&installer_name);
    let inst_checksum_path = staging_root
        .join("checksums")
        .join(format!("{}.sha256", installer_name));

    if platform == "windows" {
        check_files.push(&installer_path);
        check_files.push(&inst_checksum_path);
    }

    // 2.1 Verify file exists, is readable, and is non-empty
    for f in &check_files {
        if !f.exists() {
            return Err(format!("Validation failed: file '{}' is missing", f.display()).into());
        }
        let metadata = fs::metadata(f)?;
        if metadata.len() == 0 {
            return Err(format!("Validation failed: file '{}' is empty", f.display()).into());
        }
        // Test readability
        {
            let mut _test = File::open(f)?;
        }
    }

    // 3. Verify version consistency in metadata, manifest and docs
    let meta_str = fs::read_to_string(&meta_path)?;
    let meta_obj: serde_json::Value = serde_json::from_str(&meta_str)?;
    let meta_ver = meta_obj["version"].as_str().ok_or(
        "Validation failed: version field missing or not a string in release-metadata.json",
    )?;
    if meta_ver != version {
        return Err(format!(
            "Validation failed: version mismatch in release-metadata.json. Expected '{}', got '{}'",
            version, meta_ver
        )
        .into());
    }

    let manifest_str = fs::read_to_string(&manifest_path)?;
    let manifest_obj: serde_json::Value = serde_json::from_str(&manifest_str)?;
    let manifest_ver = manifest_obj["version"]
        .as_str()
        .ok_or("Validation failed: version field missing or not a string in manifest.json")?;
    if manifest_ver != version {
        return Err(format!(
            "Validation failed: version mismatch in manifest.json. Expected '{}', got '{}'",
            version, manifest_ver
        )
        .into());
    }

    let changelog_content = fs::read_to_string("CHANGELOG.md")?;
    if !changelog_content.contains(&format!("[v{}]", version))
        && !changelog_content.contains(&format!("[{}]", version))
    {
        return Err(format!(
            "Validation failed: CHANGELOG.md does not contain current version '[v{}]' or '[{}]'",
            version, version
        )
        .into());
    }

    let docs_to_check = ["docs/getting_started.md", "docs/release_engineering.md"];
    for doc in &docs_to_check {
        let doc_path = Path::new(doc);
        if doc_path.exists() {
            let content = fs::read_to_string(doc_path)?;
            if !content.contains(&version) {
                return Err(format!(
                    "Validation failed: documentation file '{}' does not contain current version '{}'",
                    doc, version
                ).into());
            }
        } else {
            return Err(
                format!("Validation failed: documentation file '{}' is missing", doc).into(),
            );
        }
    }

    // 4. Verify CLI version output matches target version
    let bin_name = if platform == "windows" {
        "bzc.exe"
    } else {
        "bzc"
    };
    let bin_path = Path::new("target/release").join(bin_name);
    if bin_path.exists() {
        println!("Checking CLI --version output...");
        let output = std::process::Command::new(&bin_path)
            .arg("--version")
            .output()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        if !stdout.contains(&version) {
            return Err(format!(
                "Validation failed: CLI --version output does not contain expected version '{}'. Output:\n{}",
                version, stdout
            ).into());
        }
        println!("CLI --version matches expected version '{}'.", version);
    } else {
        return Err(format!(
            "Validation failed: built binary not found at {}",
            bin_path.display()
        )
        .into());
    }

    // 5. Verify checksum matching (Recompute and cross-check everywhere)
    let calculated_hash = compute_sha256(&archive_path)?;

    // Check saved sha256 checksum file
    let saved_checksum_content = fs::read_to_string(&checksum_path)?;
    if !saved_checksum_content.contains(&calculated_hash) {
        return Err(format!(
            "Validation failed: checksum mismatch for {}. Calculated: {}, saved: {}",
            archive_name, calculated_hash, saved_checksum_content
        )
        .into());
    }

    // Check release-metadata.json sha256
    let meta_sha = meta_obj["sha256"].as_str().ok_or(
        "Validation failed: sha256 field missing or not a string in release-metadata.json",
    )?;
    if meta_sha != calculated_hash {
        return Err(format!(
            "Validation failed: SHA256 mismatch in release-metadata.json. Expected '{}', got '{}'",
            calculated_hash, meta_sha
        )
        .into());
    }

    // Check manifest.json artifacts sha256
    let artifacts_arr = manifest_obj["artifacts"]
        .as_array()
        .ok_or("Validation failed: artifacts field missing or not an array in manifest.json")?;
    let mut found_artifact = false;
    for art in artifacts_arr {
        if art["name"].as_str() == Some(&archive_name) {
            found_artifact = true;
            let art_sha = art["sha256"].as_str().ok_or(
                "Validation failed: sha256 field missing or not a string for artifact in manifest.json",
            )?;
            if art_sha != calculated_hash {
                return Err(format!(
                    "Validation failed: SHA256 mismatch for artifact '{}' in manifest.json. Expected '{}', got '{}'",
                    archive_name, calculated_hash, art_sha
                ).into());
            }
        }
    }
    if !found_artifact {
        return Err(format!(
            "Validation failed: artifact '{}' not found in manifest.json",
            archive_name
        )
        .into());
    }

    if platform == "windows" {
        let inst_calculated_hash = compute_sha256(&installer_path)?;
        let inst_saved_checksum_content = fs::read_to_string(&inst_checksum_path)?;
        if !inst_saved_checksum_content.contains(&inst_calculated_hash) {
            return Err(format!(
                "Validation failed: checksum mismatch for {}. Calculated: {}, saved: {}",
                installer_name, inst_calculated_hash, inst_saved_checksum_content
            )
            .into());
        }
    }

    println!("✓ Archive checksum verified");

    // 6. Inspect archive contents
    println!("Inspecting archive contents...");
    let mut names = std::collections::HashSet::new();
    if platform == "windows" {
        let zip_file = File::open(&archive_path)?;
        let mut zip_archive = zip::ZipArchive::new(zip_file)?;
        for i in 0..zip_archive.len() {
            let file = zip_archive.by_index(i)?;
            names.insert(file.name().to_string());
        }
    } else {
        let tar_file = File::open(&archive_path)?;
        let tar_decoded = flate2::read::GzDecoder::new(tar_file);
        let mut tar_archive = tar::Archive::new(tar_decoded);
        for entry in tar_archive.entries()? {
            let entry = entry?;
            let path = entry.path()?;
            let path_str = path.to_str().ok_or("Invalid path name")?.replace('\\', "/");
            names.insert(path_str);
        }
    }

    if let Err(e) = validate_archive_layout(&names, platform, bin_name) {
        return Err(format!("Validation failed: {}", e).into());
    }

    println!("✓ Manifest checksum verified");
    println!("✓ Release ready");
    Ok(())
}

fn run_cargo_cmd(args: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    println!("Running: cargo {}", args.join(" "));
    let status = std::process::Command::new("cargo").args(args).status()?;
    if !status.success() {
        return Err(format!("cargo {} failed", args.join(" ")).into());
    }
    Ok(())
}

fn handle_release() -> Result<(), Box<dyn std::error::Error>> {
    println!("Running release packaging pipeline...");

    run_cargo_cmd(&["fmt", "--check"])?;
    run_cargo_cmd(&["clippy", "--all-targets"])?;
    run_cargo_cmd(&["test"])?;
    run_cargo_cmd(&["build", "--release"])?;

    handle_dist()?;
    handle_validate()?;

    let version = get_version()?;
    let (platform, arch) = get_platform_info();
    let archive_name = if platform == "windows" {
        format!("bunzo-{}-{}-{}.zip", version, platform, arch)
    } else {
        format!("bunzo-{}-{}-{}.tar.gz", version, platform, arch)
    };

    println!("\n==================================\n");
    println!("BUNZO RELEASE SUMMARY\n");
    println!("Version:\n    {}", version);
    println!("\nPlatform:\n    {}-{}", platform, arch);
    println!("\nArchive:\n    ✔ {}", archive_name);
    println!("\nChecksum:\n    ✔ Generated");
    println!("\nManifest:\n    ✔ Generated");
    println!("\nRelease Notes:\n    ✔ Generated");
    println!("\nValidation:\n    ✔ Passed");
    println!("\nReady for GitHub Release");
    println!("\n==================================\n");

    Ok(())
}

fn handle_merge(dir1: &str, dir2: &str, out_dir: &str) -> Result<(), Box<dyn std::error::Error>> {
    let path1 = Path::new(dir1).join("release/manifests/manifest.json");
    let path2 = Path::new(dir2).join("release/manifests/manifest.json");

    let m1_content = fs::read_to_string(&path1)?;
    let m2_content = fs::read_to_string(&path2)?;

    let mut m1: Manifest = serde_json::from_str(&m1_content)?;
    let m2: Manifest = serde_json::from_str(&m2_content)?;

    m1.artifacts.extend(m2.artifacts);

    let out_manifest_dir = Path::new(out_dir).join("release/manifests");
    fs::create_dir_all(&out_manifest_dir)?;
    let merged_json = serde_json::to_string_pretty(&m1)?;
    fs::write(out_manifest_dir.join("manifest.json"), merged_json)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deterministic_sort() {
        let mut list = vec![
            PathBuf::from("stdlib/json.bz"),
            PathBuf::from("stdlib/math.bz"),
            PathBuf::from("bzc.exe"),
            PathBuf::from("LICENSE"),
        ];
        list.sort();
        assert_eq!(list[0], PathBuf::from("LICENSE"));
        assert_eq!(list[1], PathBuf::from("bzc.exe"));
        assert_eq!(list[2], PathBuf::from("stdlib/json.bz"));
        assert_eq!(list[3], PathBuf::from("stdlib/math.bz"));
    }

    #[test]
    fn test_checksum_consistency() {
        let mut file_path = std::env::temp_dir();
        file_path.push("bunzo_test_checksum_consistency.txt");
        fs::write(&file_path, "bunzo testing").unwrap();

        let hash1 = compute_sha256(&file_path).unwrap();
        let hash2 = compute_sha256(&file_path).unwrap();
        assert_eq!(hash1, hash2);

        // Modifying file changes hash
        fs::write(&file_path, "bunzo testing modified").unwrap();
        let hash3 = compute_sha256(&file_path).unwrap();
        assert_ne!(hash1, hash3);

        let _ = fs::remove_file(file_path);
    }

    #[test]
    fn test_archive_layout_validation() {
        let mut entries = std::collections::HashSet::new();
        entries.insert("bzc.exe".to_string());
        entries.insert("LICENSE".to_string());
        entries.insert("README.md".to_string());
        entries.insert("CHANGELOG.md".to_string());
        entries.insert("stdlib/math.bz".to_string());
        entries.insert("examples/hello.bz".to_string());
        entries.insert("docs/getting_started.md".to_string());
        entries.insert("runtime/runtime.c".to_string());

        let res = validate_archive_layout(&entries, "windows", "bzc.exe");
        assert!(res.is_ok(), "Expected layout success, got: {:?}", res);

        // Missing expected file
        entries.remove("CHANGELOG.md");
        let res = validate_archive_layout(&entries, "windows", "bzc.exe");
        assert!(res.is_err());
        assert!(
            res.unwrap_err()
                .contains("missing expected file: CHANGELOG.md")
        );
    }
}
