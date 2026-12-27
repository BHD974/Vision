"""Pure tests for the operator policy renderer, no firewall changes."""
import unittest

from render_egress import render_policy


class EgressPolicyTest(unittest.TestCase):
    def test_exact_sftp_policy_and_default_denial(self):
        policy = render_policy("sftp", "192.0.2.2", "198.51.100.10", 2222)
        self.assertIn("table inet vision_recovery_sftp {", policy)
        outbound = ('iifname "vr-sftp-host" ip saddr 192.0.2.2 '
                    'ip daddr 198.51.100.10 tcp dport 2222 accept')
        self.assertEqual(policy.count(outbound), 2)
        self.assertEqual(policy.count('iifname "vr-sftp-host" drop'), 3)
        self.assertIn("hook prerouting priority -150", policy)
        self.assertIn("hook input priority -10", policy)
        self.assertIn("hook forward priority -10", policy)
        self.assertIn('oifname "vr-sftp-host" ip saddr 198.51.100.10 '
                      'ip daddr 192.0.2.2 tcp sport 2222 ct state established accept', policy)
        self.assertIn('oifname "vr-sftp-host" drop', policy)
        self.assertNotIn("flush", policy)
        self.assertNotIn("vr-s3-host", policy)

    def test_independent_s3_interface(self):
        policy = render_policy("s3", "192.0.2.6", "203.0.113.10", 9443)
        self.assertIn("table inet vision_recovery_s3", policy)
        self.assertIn('iifname "vr-s3-host" ip saddr 192.0.2.6 '
                      'ip daddr 203.0.113.10 tcp dport 9443 accept', policy)
        self.assertNotIn("vr-sftp-host", policy)

    def test_rejects_unsafe_fields(self):
        for arguments in (
            ("local", "192.0.2.2", "198.51.100.10", 22),
            ("sftp", "192.0.2.2", "198.51.100.10", True),
            ("sftp", "192.0.2.2", "198.51.100.10", 0),
            ("sftp", "192.0.2.2", "198.51.100.10", 65536),
            ("sftp", "192.0.2.2", "192.0.2.2", 22),
            ("sftp", "192.0.2.2", "169.254.169.254", 22),
            ("sftp", "192.0.2.2", "127.0.0.1", 22),
            ("sftp", "192.0.2.2", "::1", 22),
            ("sftp", "192.0.2.2", "example.invalid", 22),
            ("sftp", "192.0.2.2", "198.51.100.10; flush ruleset", 22),
        ):
            with self.assertRaises(ValueError):
                render_policy(*arguments)


if __name__ == "__main__":
    unittest.main()
