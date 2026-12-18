"""Adversarial fixtures for the lexical reconstruction inventory."""

import hashlib
import unittest

if __package__:
    from .structure import analyze, functions, learn, placeholder, tokens
else:
    from structure import analyze, functions, learn, placeholder, tokens


class StructureTests(unittest.TestCase):
    def test_comments_and_literal_bytes(self):
        source = (
            '/*#include "fake" // Globals */ #include "a"\r\n'
            '#include /* gap */ "b"\n#include "a"\n'
            '// void main() {}\nvoid sub2(); void main(){'
            'string s = "/*//sub0 } ß"; object object1 = GetFirstPC();}'
        )
        row = analyze(source)
        self.assertEqual(row['includes'], ['a', 'b', 'a'])
        self.assertEqual(row['entrypoints'], ['main'])
        self.assertEqual(row['placeholders'], {'function': 1, 'local': 1})
        self.assertEqual(row['flags'], [])
        for token in tokens(source):
            self.assertEqual(source[token.start:token.end], token.text)

    def test_lexer_preserves_compound_operators_and_no_c_string_escape(self):
        source = 'a>>>=1; 1.f <= 0xAA && "x\\" + 4'
        self.assertEqual([t.text for t in tokens(source)],
                         ['a', '>>>=', '1', ';', '1.f', '<=', '0xAA',
                          '&&', '"x\\"', '+', '4'])

    def test_definition_spans(self):
        source = (
            'struct S {int y;}; void test(); struct S GetS(int n = (1)) {'
            'if (n) { string s="}"; } } int StartingConditional(){return 1;}'
        )
        items = list(tokens(source))
        a, b = functions(items)
        self.assertEqual((a.name, b.name), ('GetS', 'StartingConditional'))
        self.assertEqual(items[a.start].text, 'struct')
        self.assertEqual(items[a.body].text, '{')
        self.assertEqual(items[a.end-1].text, '}')
        self.assertEqual(a.end, b.start)
        self.assertEqual(b.end, len(items))
        self.assertEqual(analyze(source)['entrypoints'], ['StartingConditional'])

    def test_name_classification(self):
        for name, kind in [('structtype3', 'struct_type'), ('structGLOB_1', 'global'),
                           ('objectParam2', 'parameter'), ('int88', 'local'),
                           ('sub123', 'function'), ('nParam1', None),
                           ('d8', None), ('sub2field', None), ('xobject3', None)]:
            self.assertEqual(placeholder(name), kind)

    def test_review_flags(self):
        self.assertIn('malformed_include', analyze('#include foo')['flags'])
        self.assertIn('unterminated_comment', analyze('/*/')["flags"])
        self.assertIn('unterminated_string', analyze('"\r')['flags'])
        self.assertIn('unbalanced_delimiters', analyze('([)]')['flags'])
        self.assertIn('no_entrypoint', analyze('void main();')['flags'])
        self.assertIn('multiple_entrypoints', analyze('void main(){} void main(){}')['flags'])
        self.assertIn('globals_banner', analyze('// Globals\r\nint intGLOB_1;')['flags'])
        self.assertIn('literal_condition', analyze('void main(){if(0){}}')['flags'])


class NameEvidenceTests(unittest.TestCase):
    source = '// ß\nvoid main(){object object1 = GetFirstPC();}'
    a = 'void main(){object oPC = GetFirstPC(); Foo(oPC);}'
    b = 'void main(){object oPC = GetFirstPC(); Bar(oPC);}'

    def test_unanimous_and_order_independent(self):
        model = learn([self.a, self.b, self.a])
        row = analyze(self.source, model)
        self.assertEqual(row, analyze(self.source, learn([self.b, self.a])))
        hint, = row['suggestions']
        self.assertEqual(hint['suggested'], 'oPC')
        self.assertEqual(hint['support'], 2)
        self.assertEqual(hint['example_sha256'], min(
            hashlib.sha256(s.encode('latin-1')).hexdigest() for s in (self.a, self.b)))
        self.assertEqual(self.source[hint['start']:hint['end']], 'object1')

    def test_abstain(self):
        for training in [[self.a, self.a], [self.a, self.b, self.b.replace('oPC', 'oPlayer')]]:
            self.assertFalse(analyze(self.source, learn(training))['suggestions'])
        model = learn([self.a, self.b])
        for other in ('GetFirstPC(1)', 'GetFirstPC() + 2', 'GetPC()', 'GetFirstPC(); int oPC',
                      'GetFirstPC(); object object2 = GetFirstPC()'):
            self.assertFalse(analyze(self.source.replace('GetFirstPC()', other), model)['suggestions'])
        self.assertFalse(analyze(self.source + '/*', model)['suggestions'])
        self.assertFalse(analyze(self.source.replace('object ', 'int '), model)['suggestions'])

    def test_no_placeholder_arguments(self):
        a, b, source = (s.replace('GetFirstPC()', 'GetObject(int1)')
                        for s in (self.a, self.b, self.source))
        self.assertFalse(analyze(source, learn([a, b]))['suggestions'])


if __name__ == '__main__':
    unittest.main()
