import unittest

from anchors import recover


class AnchorTests(unittest.TestCase):
    lib = (b'void Log(string s){PrintString(s+"!");} void Echo(string s){PrintString(s+"!");}'
           b'void F(){Log("long message number one"); Log("long message number two");}')
    data = (b'#include "lib"\nvoid sub3(string x); void sub3(string x){PrintString(x+"!");}'
            b'void main(){sub3(("long message number one"+GetTag(OBJECT_SELF)));'
            b'sub3("long message number two");}')

    def test_require_distinct_unanimous_anchors(self):
        headers = {"lib": self.lib, "nwscript": b""}
        changed, rules = recover(self.data, headers)
        self.assertNotIn(b"sub3", changed)
        self.assertEqual(rules[0]["symbols"], {"sub3": "Log"})
        self.assertEqual(recover(changed, headers), (changed, []))
        for lib in (self.lib.replace(b'Log("long message number two', b'Echo("long message number two'),
                    self.lib.replace(b"number two", b"number one"),
                    self.lib.replace(b'+"!"', b'+"?"')):
            self.assertEqual(recover(self.data, dict(headers, lib=lib)), (self.data, []))
        for data in (self.data + b'int Log;', self.data.replace(b"number two", b"number one"),
                     self.data.replace(b'sub3(string x);', b'sub3(string y);')):
            self.assertEqual(recover(data, headers), (data, []))
