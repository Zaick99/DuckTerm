"""Offline CI gates. Run from the repository root with Python 3.11+."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import sys


def require(ok, message):
    if not ok:
        raise ValueError(message)


def keyboard(data, resumed):
    expected = b'asd\x7f\r\n' + (b'a' if resumed else b'')
    require(data == expected, f'iOS expected {expected.hex()}, received {data.hex()}')


def packages(v):
    return {'DuckTerm' + arch + '.exe' for arch in ('', '-Setup', '-arm64', '-Setup-arm64')} | {
        f'DuckTerm-{v}-{suffix}' for suffix in (
            'android.apk', 'ios.ipa', 'macos.dmg', 'linux-amd64.deb', 'linux-arm64.deb',
            'linux-x86_64.tar.gz', 'linux-aarch64.tar.gz')}


def check_files(names, v):
    diff = names ^ packages(v)
    require(not diff, f'missing or unexpected packages: {sorted(diff)}')


def text(name):
    return Path(name).read_text(encoding='utf-8')


def lock():
    import tomllib
    return tomllib.loads(text('Cargo.lock'))['package']


def check():
    import tomllib
    package = tomllib.loads(text('Cargo.toml'))['package']
    v = package['version']
    require(re.fullmatch(r'\d{1,6}\.\d{1,2}\.\d{1,2}', v), 'ambiguous Android versionCode')
    require([p['version'] for p in lock() if p['name'] == package['name'] and 'source' not in p] == [v], 'Cargo.lock')
    icons = len({row.split('|')[0] for row in text('src/icons.txt').splitlines() if row and not row.startswith('@')})
    for path in ('packaging/ios/build.sh', 'packaging/linux/build.sh', 'packaging/macos/build.sh',
                 'android/build.sh', 'android/app/build.gradle.kts'):
        require('Cargo.toml' in text(path), f'{path}: must derive version from Cargo.toml')
    for path, token in {
        'README.md': f'alt="Release {v}"', 'assets/readme/badge-release.svg': f'>{v}<',
        'CHANGELOG.md': f'## [{v}]', 'docs/guide.md': f'**{icons} icons**',
        'android/app/build.gradle.kts': 'versionName = ver',
        'android/build.sh': 'build --release --locked --lib',
        'packaging/ios/build.sh': 'build --release --locked',
    }.items():
        require(token in text(path), f'{path}: expected {token}')
    notes = text(f'docs/release-notes/{v}.md')
    listed = set(re.findall(r'`(DuckTerm[^`/ ]*\.(?:exe|apk|ipa|dmg|deb|tar\.gz))`', notes))
    if '**Source-only pre-release.**' in notes:
        require(not listed, 'source-only notes must not list binaries')
    else:
        check_files(listed, v)
    return v, icons


def counts(lines):
    started, skipped, passed, failed, ignored = set(), set(), set(), set(), set()
    for line in lines:
        if line.startswith('SSH_STARTED '):
            started.add(line.split()[1])
        if line.startswith('SSH_SKIPPED '):
            skipped.add(line.split()[1])
        m = re.match(r'test (\S+) \.\.\. (ok|FAILED|ignored)\b', line)
        if m:
            {'ok': passed, 'FAILED': failed, 'ignored': ignored}[m[2]].add(m[1])
    return len(started), len(started & passed), len(started & failed), len(ignored), len(skipped)


def report():
    lines = sys.stdin.read().splitlines()
    started, passed, failed, ignored, skipped = counts(lines)
    message = (f"{sys.platform}: SSH cases started {started}, passed {passed}, failed {failed}, "
               f"skipped {skipped}; ignored in integration suites {ignored}.")
    print(message)
    if 'GITHUB_STEP_SUMMARY' in os.environ:
        with open(os.environ['GITHUB_STEP_SUMMARY'], 'a', encoding='utf-8') as summary:
            print(message, file=summary)
    require(started and started == passed and not skipped, 'missing or failed SSH coverage')


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def provenance(verify, dist=Path('dist')):
    v, icons = check()
    target = dist / f'DuckTerm-{v}-provenance.json'
    names = {p.name for p in dist.iterdir()}
    if verify:
        names -= {target.name, 'SHA256SUMS.txt'}
    check_files(names, v)
    components = [{k: p[k] for k in ('name', 'version', 'source', 'checksum') if k in p} for p in lock()]
    tools = {key: os.environ[key] for key in ('RUSTUP_TOOLCHAIN', 'CARGO_NDK_VERSION', 'NDK_VERSION', 'GRADLE_VERSION')}
    record = {'version': v, 'icons': icons, 'source': os.environ['GITHUB_REPOSITORY'],
              'commit': os.environ['GITHUB_SHA'], 'tools': tools, 'cargo_lock_sha256': digest(Path('Cargo.lock')),
              'cargo_lock_components': components, 'subjects_sha256': {n: digest(dist / n) for n in names}}
    payload = (json.dumps(record, sort_keys=True, indent=2) + '\n').encode()
    if verify:
        require(target.read_bytes() == payload, 'candidate provenance mismatch')
    else:
        target.write_bytes(payload)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['keyboard', 'resume', 'report', 'check', 'record', 'verify'])
    action = parser.parse_args().action
    if action in ('keyboard', 'resume'):
        keyboard(Path('typed.bin').read_bytes(), action == 'resume')
    elif action == 'report':
        report()
    elif action == 'check':
        version, icons = check()
        print(f'DuckTerm {version}: {icons} icons')
    else:
        provenance(action == 'verify')
