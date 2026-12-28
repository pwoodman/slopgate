"""Predeclared routing and output contracts. No access to reference answers."""
import ast, json, re

def route(suite,files):
    if suite=="unity" and len(files)==1:
        path=next(iter(files))
        if path.endswith((".cs",".unity",".prefab",".asset",".gd",".js",".ts",".tsx")):
            return "probe",dict(kind="auto",target=path)
    if suite=="knockout" and set(files)=={"api.py","tests/test_calc.py"}:
        return "challenge_capability",dict(path="api.py",function="calc",argv="python -m unittest discover -s tests".split())
    if suite=="repobench" and "related.py" in files:
        return "capability_map",dict(path="related.py")

def hint(name,result):
    if name=="probe" and "issues" in result:
        return "Syntax: "+str(result["issues"][:1])[:180] if result["issues"] else ""
    if name=="probe":
        if not result["total"]:return "No local lifecycle warning. Check independently."
        return "Local warnings: "+",".join(str(i["check"]) for i in result["items"][:3])
    if name=="challenge_capability":
        return "Isolated knockout test: "+str(result["status"])
    if name=="capability_map":
        names=[str(i["candidate"]) for i in result.get("items",[]) if i.get("candidate")]
        if names:return "Related symbols: "+", ".join(names[:6])[:160]
    return ""

def prompt(suite):
    return {
        "repobench":"Return only the next line of Python code. No reasoning or fences.",
        "aider":"Return only executable Python source. Do not include explanations or fences.",
        "livecodebench":"Trace silently. Output one Python literal. If you show calculations, end with a separate line FINAL: <literal>. Quote string values.",
        "unity":"Answer exactly BUG or OK. No explanation.",
        "knockout":"Answer exactly WEAK or DETECTED. No explanation.",
    }.get(suite,"Follow the task. Use the matching functions.")

def parse(suite,text):
    # Never scan for a correct value. Only a unique, explicit terminal field is eligible.
    if suite=="livecodebench":
        markers=re.findall(r"(?m)^FINAL:[ \t]*(.*)$",text)
        if markers:
            if len(markers)!=1 or not text.splitlines()[-1].startswith("FINAL:"):
                return text,"format"
            text=markers[0].strip()
        try:ast.literal_eval(text)
        except (ValueError,SyntaxError,RecursionError):return text,"format"
        return text,"field" if markers else "direct"
    if suite in ("unity","knockout"):
        valid={"BUG","OK"} if suite=="unity" else {"WEAK","DETECTED"}
        if text not in valid:return text,"format"
    if suite=="repobench" and (not text or len(text.splitlines())!=1):return text,"format"
    if suite=="aider":
        try:tree=ast.parse(text)
        except (SyntaxError,ValueError,RecursionError):return text,"invalid_source"
        if not tree.body:return text,"invalid_source"
    return text,"direct"

# Public smoke tests only. Separate from the untouched final exercise suites.
SMOKE={
    "grade-school":"s=m.School(); s.add_student('Zoe',2); s.add_student('Jay',1); s.add_student('Jay',2); self.assertEqual(s.roster(),['Jay','Zoe']); self.assertEqual(s.added(),[True,True,False])",
    "wordy":"self.assertEqual(m.answer('What is 2 plus 5 multiplied by 3?'),21); self.assertRaises(ValueError,m.answer,'What is 2 plus?')",
    "phone-number":"p=m.PhoneNumber('+1 613-995-0253'); self.assertEqual(p.number,'6139950253'); self.assertEqual(p.area_code,'613'); self.assertEqual(p.pretty(),'(613)-995-0253')",
    "list-ops":"self.assertEqual(m.concat([[1,2],[],[3]]),[1,2,3]); self.assertEqual(m.foldl(lambda a,b:a-b,[3,1],8),4)",
    "proverb":"self.assertEqual(m.proverb('key','door',qualifier=None),['For want of a key the door was lost.','And all for the want of a key.'])",
    "transpose":"self.assertEqual(m.transpose('a\\nbc'),'ab\\n c')",
    "dominoes":"self.assertIsNone(m.can_chain([(2,3)])); self.assertEqual(m.can_chain([]),[])",
    "affine-cipher":"self.assertEqual(m.encode('abc',3,1),'beh'); self.assertEqual(m.decode('beh',3,1),'abc')",
    "pig-latin":"self.assertEqual(m.translate('queen apple'),'eenquay appleay')",
    "variable-length-quantity":"self.assertEqual(m.encode([129]),[129,1]); self.assertEqual(m.decode([129,1]),[129])",
}
def smoke(judge,exercise,answer):
    code=("import unittest, "+exercise.replace("-","_")+" as m\nclass Public(unittest.TestCase):\n"
          "    def test_example(self):\n        "+SMOKE[exercise]+"\n")
    result=judge.test(exercise,answer,code.encode())
    return result["green"] and result["count"]==1
