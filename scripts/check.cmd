@echo off
rem Runs the checks every commit must pass (AGENTS.md section 7).
rem Usage: scripts\check.cmd
setlocal
cd /d "%~dp0.."
echo ==^> cargo fmt
cargo fmt --all --check || exit /b 1
echo ==^> cargo clippy
cargo clippy --workspace --all-targets --locked -- -D warnings || exit /b 1
echo ==^> cargo test
cargo test --workspace --locked || exit /b 1
echo All checks passed.
