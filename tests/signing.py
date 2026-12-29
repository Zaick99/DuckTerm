"""Local signing gates: ephemeral keys, no remote access or publication."""
import base64
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[1]
JOBS = yaml.safe_load((ROOT / '.github/workflows/release.yml').read_text())['jobs']


class Signing(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.cwd = Path(tmp.name)
        self.env = dict(PATH=f'{tmp.name}:{os.environ["PATH"]}', LD_LIBRARY_PATH=os.getenv('LD_LIBRARY_PATH', ''), HOME=tmp.name, TMPDIR=tmp.name, V='1.2.3')
        self.dist = self.cwd / 'dist'
        self.dist.mkdir()

    def run_cmd(self, *args, ok=True, **env):
        p = subprocess.run(args, cwd=self.cwd, env={**self.env, **env}, capture_output=True, text=True)
        self.assertEqual(p.returncode == 0, ok, (args[0], p.stderr))
        return p.stdout

    def script(self, name, body):
        path = self.cwd / name
        path.write_text('#!/bin/sh\nset -eu\n' + body)
        path.chmod(0o700)

    def test_android(self):
        (self.cwd / 'android').mkdir()
        shutil.copy(ROOT / 'android/build.sh', self.cwd / 'android')
        (self.cwd / 'Cargo.toml').write_text('version = "1.2.3"\n')
        self.script('cargo', 'touch started')
        self.run_cmd('sh', 'android/build.sh', ok=False)
        self.assertFalse((self.cwd / 'started').exists(), 'must stop before compilation')
        # Only compilation is stubbed. Build and sign a real minimal APK.
        (self.cwd / 'AndroidManifest.xml').write_text('<manifest package="test.duckterm"><application/></manifest>')
        self.run_cmd('aapt', 'package', '-M', 'AndroidManifest.xml', '-F', 'unsigned.apk')
        self.script('gradle', '''out=android/app/build/outputs/apk/release
mkdir -p "$out"
apksigner sign --ks "$ANDROID_KEYSTORE" --ks-key-alias "$ANDROID_KEY_ALIAS" --ks-pass env:ANDROID_KEYSTORE_PASSWORD --out "$out/app-release.apk" unsigned.apk
''')
        self.run_cmd('sh', 'android/build.sh', '--preview')
        self.assertEqual([x.name for x in self.dist.iterdir()], ['DuckTerm-1.2.3-android-preview.apk'])
        key = self.cwd / 'test.jks'
        self.run_cmd('keytool', '-genkeypair', '-keystore', key, '-storepass', 'testing', '-alias', 'test', '-keyalg', 'RSA', '-dname', 'CN=test')
        self.env.update(ANDROID_KEYSTORE=str(key), ANDROID_KEYSTORE_PASSWORD='testing', ANDROID_KEY_ALIAS='test')
        self.run_cmd('sh', 'android/build.sh', ok=False)
        self.run_cmd('sh', 'android/build.sh', ANDROID_CERT_SHA256='0'*64, ok=False)
        apk = self.dist / 'DuckTerm-1.2.3-android.apk'
        self.assertFalse(apk.exists())
        digest = self.run_cmd('bash', '-eo', 'pipefail', '-c', 'keytool -exportcert -keystore test.jks -alias test -storepass testing | sha256sum').split()[0]
        self.run_cmd('sh', 'android/build.sh', ANDROID_CERT_SHA256=digest)
        self.assertTrue(apk.is_file())

    def test_release_gate(self):
        steps = JOBS['release']['steps']
        publish = next(i for i, s in enumerate(steps) if 'gh release create' in s.get('run', ''))
        verify = next((s['run'] for s in steps[:publish] if 'ssh-keygen -Y verify' in s.get('run', '')), None)
        self.assertIsNotNone(verify, 'missing offline signature gate before publication')
        self.assertNotIn('gh ', verify)
        (self.cwd / 'assets').mkdir()
        signers = self.cwd / 'assets/signers.pub'
        signers.touch()
        self.run_cmd('ssh-keygen', '-q', '-t', 'ed25519', '-N', '', '-f', 'test')
        apk = self.dist / 'DuckTerm-1.2.3-android.apk'
        apk.write_bytes(b'fixture')
        for name in ['DuckTerm.exe', 'DuckTerm-arm64.exe', 'DuckTerm-Setup.exe', 'DuckTerm-Setup-arm64.exe']:
            (self.dist / name).write_bytes(b'fixture')
        for suffix in ['ios.ipa', 'macos.dmg', 'linux-amd64.deb', 'linux-arm64.deb', 'linux-aarch64.tar.gz', 'linux-x86_64.tar.gz']:
            (self.dist / ('DuckTerm-1.2.3-' + suffix)).write_bytes(b'fixture')
        manifest = self.dist / 'SHA256SUMS.txt'
        manifest.write_text(self.run_cmd('bash', '-c', 'cd dist && sha256sum DuckTerm*'))
        self.run_cmd('ssh-keygen', '-Y', 'sign', '-n', 'duckterm', '-f', 'test', manifest)
        sig = Path(str(manifest) + '.sig')
        encoded = base64.b64encode(sig.read_bytes()).decode()
        sig.unlink()
        def gate(ok, **env):
            sig.unlink(missing_ok=True)
            self.run_cmd('bash', '-euo', 'pipefail', '-c', verify, ok=ok, **env)
        gate(False, SIGNATURE=encoded)
        shutil.copy(self.cwd / 'test.pub', signers)
        gate(False, SIGNATURE='')
        gate(False, SIGNATURE=encoded, V='1.2.4')
        gate(True, SIGNATURE=encoded)
        (self.dist / 'DuckTerm.exe').unlink()
        manifest.write_text(self.run_cmd('bash', '-c', 'cd dist && sha256sum DuckTerm*'))
        sig.unlink()
        self.run_cmd('ssh-keygen', '-Y', 'sign', '-n', 'duckterm', '-f', 'test', manifest)
        gate(False, SIGNATURE=base64.b64encode(sig.read_bytes()).decode())
        (self.dist / 'DuckTerm.exe').write_bytes(b'fixture')
        manifest.write_text(self.run_cmd('bash', '-c', 'cd dist && sha256sum DuckTerm*'))
        apk.write_bytes(b'changed')
        gate(False, SIGNATURE=encoded)
        manifest.write_text(self.run_cmd('bash', '-c', 'cd dist && sha256sum DuckTerm*'))
        gate(False, SIGNATURE=encoded)


if __name__ == '__main__':
    unittest.main()