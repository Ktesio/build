import unittest

from storage import key


class Storage(unittest.TestCase):
    def test_wire_keys(self):
        self.assertEqual(key("AcME", "Logo"), "v2/acme/Logo")
        self.assertEqual(key("A/B", "É +%/"), "v2/a%2Fb/%C3%89%20%2B%25%2F")
