use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn run_stress_and_regression_tests() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let tests_dir = Path::new(manifest_dir).join("../tests");

    // Gather all .bz files recursively
    let mut test_files = Vec::new();
    find_bz_files(&tests_dir, &mut test_files);

    if test_files.is_empty() {
        println!("No tests found in {}", tests_dir.display());
        return;
    }

    let mut failed = 0;
    let mut passed = 0;

    for file in test_files {
        let relative_path = file.strip_prefix(&tests_dir).unwrap_or(&file);
        match run_test_file(&file) {
            Ok(_) => {
                println!("Test {} ... ok", relative_path.display());
                passed += 1;
            }
            Err(e) => {
                println!("Test {} ... FAILED: {}", relative_path.display(), e);
                failed += 1;
            }
        }
    }

    println!("\nTest result: {} passed, {} failed", passed, failed);
    assert_eq!(failed, 0, "Some regression tests failed");
}

fn find_bz_files(dir: &Path, files: &mut Vec<PathBuf>) {
    if !dir.exists() {
        return;
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries {
            if let Ok(entry) = entry {
                let path = entry.path();
                if path.is_dir() {
                    find_bz_files(&path, files);
                } else if path.extension().map_or(false, |ext| ext == "bz") {
                    files.push(path);
                }
            }
        }
    }
}

struct TestAnnotation {
    expect: ExpectKind,
    stdout: Option<String>,
    no_codegen: bool,
}

enum ExpectKind {
    Success,
    Error(String),
    RuntimeError(String),
}

fn parse_annotations(path: &Path) -> Result<TestAnnotation, String> {
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut expect = ExpectKind::Success;
    let mut stdout = None;
    let mut no_codegen = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("// @expect:") {
            let val = trimmed.strip_prefix("// @expect:").unwrap().trim();
            if val == "success" {
                expect = ExpectKind::Success;
            } else if val.starts_with("error") {
                let code = val.strip_prefix("error").unwrap().trim().to_string();
                expect = ExpectKind::Error(code);
            } else if val.starts_with("runtime_error") {
                let code = val
                    .strip_prefix("runtime_error")
                    .unwrap()
                    .trim()
                    .to_string();
                expect = ExpectKind::RuntimeError(code);
            }
        } else if trimmed.starts_with("// @stdout:") {
            let val = trimmed
                .strip_prefix("// @stdout:")
                .unwrap()
                .trim()
                .to_string();
            stdout = Some(val);
        } else if trimmed == "// @no-codegen" {
            no_codegen = true;
        }
    }

    Ok(TestAnnotation {
        expect,
        stdout,
        no_codegen,
    })
}

fn run_test_file(path: &Path) -> Result<(), String> {
    let annotations = parse_annotations(path)?;
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;

    // 1. Run Lexer & Parser
    let tokens = match bzc::lexer::tokenize(&content) {
        Ok(t) => t,
        Err(e) => return verify_err(e.to_string(), &annotations.expect),
    };

    let program = match bzc::parser::parse(tokens) {
        Ok(p) => p,
        Err(e) => return verify_err(e.to_string(), &annotations.expect),
    };

    // 2. Run Semantic Analysis
    if let Err(e) = bzc::semantic::analyze(&program) {
        return verify_err(e.to_string(), &annotations.expect);
    }

    // 3. Run Type Checking
    if let Err(e) = bzc::typechecker::check(&program) {
        return verify_err(e.to_string(), &annotations.expect);
    }

    // If we expected a compiler error, but reached here, it's a failure!
    if let ExpectKind::Error(code) = &annotations.expect {
        if code == "BZ1008" {
            let temp_dir = std::env::temp_dir().join("bunzo_test_bins");
            let exe_path = temp_dir.join("test_oop_check");
            let build_output = Command::new("cargo")
                .arg("run")
                .arg("-q")
                .arg("--bin")
                .arg("bzc")
                .arg("--")
                .arg("build")
                .arg(path)
                .arg("-o")
                .arg(&exe_path)
                .output()
                .map_err(|e| e.to_string())?;
            let stderr_str = String::from_utf8_lossy(&build_output.stderr);
            if stderr_str.contains("BZ1008") {
                return Ok(());
            } else {
                return Err(format!(
                    "Expected codegen error BZ1008, but got:\n{}",
                    stderr_str
                ));
            }
        }
        return Err(format!(
            "Expected compiler error {}, but compilation succeeded",
            code
        ));
    }

    // 4. Run Interpreter
    let mut buffer = Vec::new();
    let interp_res = {
        let mut interpreter = bzc::runtime::eval::Interpreter::new(&mut buffer);
        interpreter.interpret(program)
    };

    match interp_res {
        Ok(_) => {
            if let ExpectKind::RuntimeError(code) = &annotations.expect {
                return Err(format!(
                    "Expected runtime error {}, but interpreter succeeded",
                    code
                ));
            }
            let output = String::from_utf8(buffer).map_err(|e| e.to_string())?;
            if let Some(expected_stdout) = &annotations.stdout {
                if !output.contains(expected_stdout) {
                    return Err(format!(
                        "Stdout mismatch!\nExpected to contain: {:?}\nActual output: {:?}",
                        expected_stdout, output
                    ));
                }
            }
        }
        Err(e) => {
            if let ExpectKind::RuntimeError(code) = &annotations.expect {
                if !e.to_string().contains(code) {
                    return Err(format!(
                        "Expected runtime error containing {}, but got: {:?}",
                        code, e
                    ));
                }
            } else {
                return Err(format!("Interpreter failed unexpectedly: {:?}", e));
            }
        }
    }

    // 5. Run C Codegen / Compilation if @expect: success and not no-codegen
    if !annotations.no_codegen && matches!(annotations.expect, ExpectKind::Success) {
        let temp_dir = std::env::temp_dir().join("bunzo_test_bins");
        fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;

        let file_stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("test_bin");
        let exe_name = if cfg!(windows) {
            format!("{}.exe", file_stem)
        } else {
            file_stem.to_string()
        };
        let exe_path = temp_dir.join(exe_name);

        if exe_path.exists() {
            fs::remove_file(&exe_path).ok();
        }

        let build_output = Command::new("cargo")
            .arg("run")
            .arg("-q")
            .arg("--bin")
            .arg("bzc")
            .arg("--")
            .arg("build")
            .arg(path)
            .arg("-o")
            .arg(&exe_path)
            .output()
            .map_err(|e| e.to_string())?;

        if !build_output.status.success() {
            let stderr_str = String::from_utf8_lossy(&build_output.stderr);
            return Err(format!("bzc build failed:\n{}", stderr_str));
        }

        // Run the generated binary
        let run_output = Command::new(&exe_path)
            .output()
            .map_err(|e| e.to_string())?;

        if !run_output.status.success() {
            let stderr_str = String::from_utf8_lossy(&run_output.stderr);
            return Err(format!(
                "Executable failed with exit code {:?}:\n{}",
                run_output.status.code(),
                stderr_str
            ));
        }

        let stdout_str = String::from_utf8_lossy(&run_output.stdout);
        if let Some(expected_stdout) = &annotations.stdout {
            if !stdout_str.contains(expected_stdout) {
                return Err(format!(
                    "Compiled executable stdout mismatch!\nExpected to contain: {:?}\nActual output: {:?}",
                    expected_stdout, stdout_str
                ));
            }
        }
    }

    Ok(())
}

fn verify_err(err_str: String, expect: &ExpectKind) -> Result<(), String> {
    match expect {
        ExpectKind::Error(code) => {
            if err_str.contains(code) {
                Ok(())
            } else {
                Err(format!(
                    "Expected compiler error containing {}, but got: {:?}",
                    code, err_str
                ))
            }
        }
        _ => Err(format!("Compilation failed unexpectedly: {:?}", err_str)),
    }
}
