"""Ambiguity controls for call-based helper reconstruction."""

import unittest

from callers import learn, recover


class CallerTests(unittest.TestCase):
    header = {"lib": b"void SetFlag(int n){}"}
    data = (b'#include "lib"\nvoid sub2(int x); void sub2(int x){} '
            b'void main(){sub2(FLAG_ALWAYS); PrintString("sub2");}')
    samples = [(str(i), b"void main(){SetFlag(FLAG_ALWAYS);}") for i in range(8)]

    def test_voting(self):
        self.assertFalse(learn(self.samples[:7] * 10))
        self.assertFalse(learn(self.samples + [("new", b"void main(){Reset(FLAG_ALWAYS);}")]))
        self.assertEqual(learn(self.samples), learn(reversed(self.samples)))

    def test_calls(self):
        model = learn(self.samples)
        fixed, log = recover(self.data, self.header, model)
        self.assertEqual(log[0]["arguments"]["FLAG_ALWAYS"]["support"], 8)
        self.assertIn(b'void main(){SetFlag(FLAG_ALWAYS); PrintString("sub2");}', fixed)
        self.assertEqual(recover(fixed, self.header, model), (fixed, []))
        for wrong in (self.data.replace(b"int", b"string"), self.data + b"void X(){sub2(1);}",
                      self.data.replace(b"FLAG_ALWAYS", b"123"), self.data + b"int SetFlag;",
                      self.data.replace(b"x){}", b"x){PrintInteger(x);}")):
            self.assertEqual(recover(wrong, self.header, model), (wrong, []))
        for header in ({}, {"lib": self.header["lib"]*2}, {"lib": b"void SetFlag(int n){Go();}"}):
            self.assertEqual(recover(self.data, header, model), (self.data, []))
