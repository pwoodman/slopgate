import ast
import operator
from pathlib import Path

def evaluate(source, name, x, y):
    if len(source)>1200 or not source.startswith("def "+name+"(x, y):\n"):
        raise ValueError("Preserve the function signature")
    fn, = ast.parse(source).body
    stmt, = fn.body
    if type(stmt) is not ast.Return or len(list(ast.walk(stmt)))>25:
        raise ValueError("Use one arithmetic return statement")
    def calc(node):
        if type(node) is ast.Name:
            return {"x":x,"y":y}[node.id]
        if type(node) is ast.Constant and type(node.value) is int and abs(node.value)<100:
            return node.value
        if type(node) is ast.BinOp:
            op = {ast.Add:operator.add,ast.Sub:operator.sub,ast.Mult:operator.mul}[type(node.op)]
            return op(calc(node.left),calc(node.right))
        raise ValueError("Use only x, y, integers and +, - or *")
    return calc(stmt.value)
