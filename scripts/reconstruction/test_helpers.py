"""Exercise alias recognition independently from the mandatory compiler gate."""

from unittest import TestCase, main

if __package__:
    from .helpers import recover
else:
    from helpers import recover


def proposal(body):
    return b'#include "Api"\r\n' + body


class HelperTests(TestCase):
    def test_recursive_and_dependent_calls(self):
        headers = {
            "api": b'#include "leaf"\nvoid Start(){Step(7); Step(2);}',
            "leaf": b'void Step(int n){if(n>1){Step(n-1);}else if(n==1){Speak("end");}}',
        }
        data = proposal(b'void sub1(); void sub2(int x);\r\n'
                        b'void sub1(){sub2(7); sub2(2);}\r\n'
                        b'void sub2(int x){if((x>1)){sub2((x-1));}'
                        b'else {if((x==1)){Speak("end");}}}\r\n'
                        b'void main(){sub1(); sub2(3); PrintString("sub1");} // sub2')
        out, edits = recover(data, headers)
        self.assertEqual([e["symbols"] for e in edits], [{"sub2": "Step"}, {"sub1": "Start"}])
        self.assertEqual(out, proposal(b' \r\n\r\n\r\n'
                                       b'void main(){Start(); Step(3); PrintString("sub1");} // sub2'))
        self.assertEqual(recover(out, headers), (out, []))
        self.assertEqual(recover(data, dict(reversed(headers.items()))), (out, edits))

    def test_constants_and_call_defaults(self):
        h = {"api": b'void Roll(){int n=Dice(); Show(FLAG,n,1.0f);}',
             "nwscript": b'int FLAG=4; int Dice(int count=1); void Show(int i,int n,float f);'}
        data = proposal(b'void sub2(){int x=Dice(1); Show(4,x,1.0);} void main(){sub2();}')
        self.assertIn(b'void main(){Roll();}', recover(data, h)[0])
        for wrong in (data.replace(b"Dice(1)", b"Dice(2)"), data.replace(b"4,x", b"5,x")):
            self.assertEqual(recover(wrong, h), (wrong, []))
        self.assertEqual(recover(data, {"api": h["api"]}), (data, []))

    def test_ambiguity_shadowing_and_directives(self):
        h = b'int Score(int x){return x+3+1;}'
        data = proposal(b'int sub1(int n){return n+3+1;} void main(){sub1(4);}')
        for headers in ({"api": h+h.replace(b"Score", b"Count")},
                        {"api": b'#include "missing"\n'+h},
                        {"other": h}):
            self.assertEqual(recover(data, headers), (data, []))
        for wrong in (data.replace(b"int n", b"int n=0"),
                      data.replace(b"sub1(4);", b"int Score; sub1(4);"),
                      data.replace(b"sub1(4);", b"int sub1=2;"),
                      data.replace(b"return n", b"int n; return n"),
                      data.replace(b"return n", b"return 3"),
                      data.replace(b'#include', b'// #include'),
                      data + b'int sub2(int y){return y+3+1;}'):
            self.assertEqual(recover(wrong, {"api": h}), (wrong, []))

    def test_loop_and_declaration_list(self):
        header = b"void Find(){object a,b; int i=0; for(i; i<3; i++){Check(a,b,i);}}"
        data = proposal(b"void sub1(){object x; object y; int n=0; n; "
                        b"while((n<3)){Check(x,y,n); (n++);}} void main(){sub1();}")
        self.assertIn(b"void main(){Find();}", recover(data, {"api": header})[0])
        for altered in (header.replace(b"i++", b"i--"), header.replace(b"a,b,i", b"b,a,i")):
            self.assertEqual(recover(data, {"api": altered}), (data, []))
        # continue in a for loop still runs the increment, unlike while.
        header = header.replace(b"Check(", b"if(i==1){continue;} Check(")
        data = data.replace(b"Check(", b"if(n==1){continue;} Check(")
        self.assertEqual(recover(data, {"api": header}), (data, []))

    def test_operator_grouping(self):
        for a, b in ((b"n+3*4", b"(n+3)*4"), (b"n-3-4", b"n-(3-4)"),
                     (b"-(n*3)", b"-n*3"), (b"n+3+4", b"n+(3+4)")):
            header = b"int Calc(int n){return "+a+b";}"
            data = proposal(b"int sub1(int n){return "+b+b";} void main(){sub1(1);}")
            self.assertEqual(recover(data, {"api": header}), (data, []))


if __name__ == "__main__":
    main()
