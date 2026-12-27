"""Offline S3 configuration tests; no connections or real secrets."""
import json
from pathlib import Path
import re
import tempfile
import unittest

from s3_config import CA, CONFIG, CREDENTIALS, load_s3


class S3ConfigTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.config = {
            "ip": "192.0.2.10", "port": 9443, "bucket": "vision-test",
            "prefix": "recovery/one", "region": "us-east-1",
        }
        self.write(CONFIG, json.dumps(self.config))
        self.write(CREDENTIALS, "[default]\naws_access_key_id=synthetic\n"
                   "aws_secret_access_key=synthetic-test-secret\n")
        bundle = Path("/etc/ssl/certs/ca-certificates.crt").read_text(encoding="ascii")
        certificate = re.search(
            r"-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----",
            bundle, re.DOTALL,
        )
        self.assertIsNotNone(certificate)
        self.write(CA, certificate.group(0) + "\n")

    def write(self, name, value):
        path = self.root / name
        path.write_text(value, encoding="ascii")
        path.chmod(0o600)

    def test_https_path_style_and_file_credentials(self):
        repo, options, environment = load_s3(self.root)
        self.assertEqual(repo, "s3:https://192.0.2.10:9443/vision-test/recovery/one")
        self.assertEqual(options, (
            "--cacert", str(self.root / CA),
            "-o", "s3.bucket-lookup=path", "-o", "s3.region=us-east-1",
        ))
        self.assertEqual(environment["AWS_SHARED_CREDENTIALS_FILE"],
                         str(self.root / CREDENTIALS))
        self.assertNotIn("AWS_SECRET_ACCESS_KEY", environment)
        self.assertNotIn("synthetic-test-secret", str((repo, options, environment)))

    def test_rejects_arbitrary_endpoints_and_prefixes(self):
        for changes in (
            {"ip": "example.invalid"}, {"ip": "169.254.169.254"},
            {"ip": "127.0.0.1"}, {"port": True}, {"port": 0},
            {"bucket": "bucket.example"}, {"prefix": "repo/../other"},
            {"prefix": "/absolute"}, {"prefix": "repo?query"},
            {"region": "bad region"}, {"endpoint": "http://example.invalid"},
        ):
            self.write(CONFIG, json.dumps({**self.config, **changes}))
            with self.assertRaises((ValueError, OSError)):
                load_s3(self.root)

    def test_rejects_invalid_trust_and_credential_files(self):
        self.write(CREDENTIALS, "[default]\ncredential_process=untrusted\n")
        with self.assertRaises(ValueError):
            load_s3(self.root)
        self.write(CREDENTIALS, "[default]\naws_access_key_id=synthetic\n"
                   "aws_secret_access_key=synthetic-test-secret\n")
        (self.root / CREDENTIALS).chmod(0o644)
        with self.assertRaises(ValueError):
            load_s3(self.root)
        (self.root / CREDENTIALS).chmod(0o600)
        self.write(CA, "not a certificate")
        with self.assertRaises((ValueError, OSError)):
            load_s3(self.root)
