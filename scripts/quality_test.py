"""Offline regression tests: python3 scripts/quality_test.py."""
from pathlib import Path
import unittest
from unittest.mock import patch
import tempfile
import quality


class Quality(unittest.TestCase):
    def test_keyboard(self):
        quality.keyboard(b'asd\x7f\r\n', False)
        quality.keyboard(b'asd\x7f\r\na', True)
        for data in (b'', b'sd\x7f\r\n', b'asd\x08\r\n', b'asd\x7f\n', b'asd\x7f\r', b'asd\x7f\r\nX'):
            with self.assertRaises(ValueError):
                quality.keyboard(data, False)
        with self.assertRaises(ValueError):
            quality.keyboard(b'asd\x7f\r\n', True)

    def test_release(self):
        version, icons = quality.check()
        self.assertIn(f'{icons} icons', Path('docs/guide.md').read_text())
        names = quality.packages(version)
        self.assertEqual(len(names), 11)
        self.assertIn('DuckTerm-Setup-arm64.exe', names)
        with self.assertRaises(ValueError):
            quality.check_files(names | {'unknown.apk'}, version)
        with self.assertRaises(ValueError):
            quality.check_files(names - {'DuckTerm.exe'}, version)

    def test_provenance(self):
        version, _ = quality.check()
        fixture = {k: 'test' for k in ('GITHUB_REPOSITORY', 'GITHUB_SHA', 'RUSTUP_TOOLCHAIN',
                                      'CARGO_NDK_VERSION', 'NDK_VERSION', 'GRADLE_VERSION')}
        with tempfile.TemporaryDirectory() as tmp, patch.dict('os.environ', fixture):
            dist = Path(tmp)
            for name in quality.packages(version):
                (dist / name).write_bytes(b'package fixture')
            quality.provenance(False, dist)
            quality.provenance(True, dist)
            with patch.dict('os.environ', GITHUB_SHA='other'), self.assertRaises(ValueError):
                quality.provenance(True, dist)
            (dist / 'DuckTerm.exe').write_bytes(b'changed')
            with self.assertRaises(ValueError):
                quality.provenance(True, dist)

    def test_workflows_are_pinned_and_keep_no_token(self):
        for path in Path(quality.__file__).parents[1].glob('.github/workflows/*.yml'):
            lines = path.read_text().splitlines()
            for n, line in enumerate(lines):
                if 'uses:' not in line:
                    continue
                self.assertRegex(line, r'@[0-9a-f]{40}(\s|$)', f'{path.name}:{n + 1}')
                if 'actions/checkout@' in line:
                    self.assertIn('persist-credentials: false', ' '.join(lines[n:n + 4]), f'{path.name}:{n + 1}')

    def test_ssh_report(self):
        lines = ['SSH_STARTED a', 'SSH_STARTED a', 'SSH_STARTED b',
                 'test a ... ok', 'test b ... FAILED', 'test c ... ignored',
                 'test local ... ok', 'SSH_SKIPPED d', 'test d ... ok']
        self.assertEqual(quality.counts(lines), (2, 1, 1, 1, 1))


if __name__ == '__main__':
    unittest.main()
