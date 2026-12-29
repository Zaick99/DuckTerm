# Contributing to DuckTerm

Start with a clean checkout and a current stable Rust toolchain (minimum in `Cargo.toml`). On Debian/Ubuntu install build tools, `pkg-config` and `libudev-dev`. From the repository root:

```sh
cargo test --locked --test readme the_badge_tells_this_version
python3 -B scripts/quality_test.py
```

The first command must run one test, not zero. Python 3.11+ is needed for the second. Cargo may need to populate its dependency cache on first use. Never regenerate `Cargo.lock` just to make a check pass; explain intentional dependency changes in the PR.

## Local network fixture

Use a disposable Linux account or VM with OpenSSH client and server installed (`/usr/sbin/sshd`, `ssh-agent`, `ssh-add`, `ssh-keygen`). Make sure `/run/sshd` exists if your distribution needs it. Do not start a public listener or use production accounts. The fixture starts a separate daemon on loopback with temporary keys and a free port.

```sh
DUCKTERM_REQUIRE_SSHD=1 cargo test --locked --test ssh common::refusing_unknown_host_ends_handshake -- --show-output
DUCKTERM_REQUIRE_SSHD=1 cargo test --locked --test roads tunnels_come_and_go_while_the_session_is_open -- --show-output
```

Expect `SSH_STARTED` and a passing test in each run. Without the variable outside CI, a missing daemon prints `SSH_SKIPPED` with `--show-output` but libtest may still say `ok`. `bash scripts/quality_ssh.sh` runs the Unix checks with required prerequisites and counts distinct cases, not hosts. Windows runs a separate loopback handshake refusal, not the Unix login suites.

## Pull requests

- Reproduce with a failing test, keep the fix focused, and state what you ran and what you could not test. Check `cargo test --locked`, `cargo build --locked --features phone`, `cargo clippy --locked --all-targets` and `cargo fmt --all -- --check`. Avoid unrelated formatting changes; CI gates new Rust files and reports legacy differences.
- Include OS, shell, version, expected and actual output. Invent the entire example: `lab-a`, `user@example.invalid`, `/tmp/lab.txt` containing `hello`. Recreate screenshots in an empty account; do not blur a real session and assume it is safe.
- Do not attach real profiles, vault exports, keys, remote paths, environment dumps, shell history, packet captures or raw logs. For sensitive issues follow [SECURITY](SECURITY.md), not a public issue.
- Maintainers: require every desktop matrix job, `msrv` and `consistency` in branch protection. Workflow failure alone does not configure a merge block. Never grant production secrets to PR checks.
