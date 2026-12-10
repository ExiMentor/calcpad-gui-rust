#!/usr/bin/env python3
"""CalcpadCE symbolic algebra service (SymPy).

Reads a JSON list of requests from stdin, writes a JSON list of results to
stdout. A request is {"line": "#solve U = R*I for R"} (also #simplify,
#expand, #factor). Expressions are read by a small restricted parser that
maps CalcPad syntax to SymPy objects explicitly; nothing is evaluated as
Python (no eval/exec). Every identifier is a plain symbol: numerical values
of worksheet or global variables are never substituted.

Result: {"ok": bool, "op": str, "items": [{"calcpad": str, "html": str}],
"display": str (HTML of the whole result), "conditions": [str],
"notes": [str], "error": str}
"""
import json
import re
import signal
import sys

import sympy
from sympy import S

TIME_LIMIT = 15  # seconds per request

# ---------------------------------------------------------------- parser

FUNCTIONS = {
    "sin": sympy.sin, "cos": sympy.cos, "tan": sympy.tan, "cot": sympy.cot,
    "sec": sympy.sec, "csc": sympy.csc,
    "asin": sympy.asin, "acos": sympy.acos, "atan": sympy.atan, "acot": sympy.acot,
    "sinh": sympy.sinh, "cosh": sympy.cosh, "tanh": sympy.tanh,
    "asinh": sympy.asinh, "acosh": sympy.acosh, "atanh": sympy.atanh,
    "exp": sympy.exp, "ln": sympy.log, "sqrt": sympy.sqrt, "sqr": sympy.sqrt,
    "cbrt": lambda x: sympy.root(x, 3), "abs": sympy.Abs,
    "log": lambda x: sympy.log(x, 10), "log_2": lambda x: sympy.log(x, 2),
    "root": lambda x, n: sympy.root(x, n), "atan2": lambda y, x: sympy.atan2(y, x),
}
CONSTANTS = {"π": sympy.pi, "pi": sympy.pi, "e": sympy.E}
TOKEN = re.compile(r"\s*(?:(\d+(?:[.,]\d+)?(?:[eE][+-]?\d+)?|\.\d+)|([^\W\d][\w′″‴]*)|(\^|\*|/|\+|-|−|·|×|÷|\(|\)|;|,|√|=))", re.UNICODE)


class ParseError(Exception):
    pass


def tokenize(text):
    pos, out = 0, []
    text = text.strip()
    while pos < len(text):
        m = TOKEN.match(text, pos)
        if not m or m.end() == pos:
            raise ParseError(f'unexpected character "{text[pos]}"')
        num, name, op = m.groups()
        if num is not None:
            out.append(("num", num.replace(",", ".")))
        elif name is not None:
            out.append(("name", name))
        else:
            out.append(("op", {"−": "-", "·": "*", "×": "*", "÷": "/"}.get(op, op)))
        pos = m.end()
    return out


class Parser:
    def __init__(self, tokens):
        self.t, self.i = tokens, 0

    def peek(self):
        return self.t[self.i] if self.i < len(self.t) else (None, None)

    def take(self, value=None):
        tok = self.peek()
        if value is not None and tok[1] != value:
            raise ParseError(f'expected "{value}"' + (f' but found "{tok[1]}"' if tok[1] else " at the end"))
        self.i += 1
        return tok

    def parse(self):
        e = self.expr()
        if self.i != len(self.t):
            raise ParseError(f'unexpected "{self.peek()[1]}"')
        return e

    def expr(self):
        e = self.term()
        while self.peek()[1] in ("+", "-"):
            op = self.take()[1]
            r = self.term()
            e = e + r if op == "+" else e - r
        return e

    def term(self):
        e = self.unary()
        while self.peek()[1] in ("*", "/"):
            op = self.take()[1]
            r = self.unary()
            e = e * r if op == "*" else e / r
        return e

    def unary(self):
        if self.peek()[1] == "-":
            self.take()
            return -self.unary()
        if self.peek()[1] == "+":
            self.take()
            return self.unary()
        return self.power()

    def power(self):
        base = self.atom()
        if self.peek()[1] == "^":
            self.take()
            return base ** self.unary()  # right-associative, allows a^-b
        return base

    def atom(self):
        kind, val = self.peek()
        if kind == "num":
            self.take()
            return sympy.Rational(val)
        if kind == "name":
            self.take()
            if self.peek()[1] == "(":
                if val not in FUNCTIONS:
                    raise ParseError(f'function "{val}" is not supported in symbolic calculations')
                self.take("(")
                args = [self.expr()]
                while self.peek()[1] in (";", ","):
                    self.take()
                    args.append(self.expr())
                self.take(")")
                try:
                    return FUNCTIONS[val](*args)
                except TypeError:
                    raise ParseError(f'wrong number of arguments for "{val}"')
            if val in CONSTANTS:
                return CONSTANTS[val]
            return sympy.Symbol(val)
        if val == "√":
            self.take()
            return sympy.sqrt(self.power())
        if val == "(":
            self.take()
            e = self.expr()
            self.take(")")
            return e
        raise ParseError("expression expected" + (f' at "{val}"' if val else " at the end"))


def parse(text):
    if not text.strip():
        raise ParseError("empty expression")
    return Parser(tokenize(text)).parse()


# ---------------------------------------------------------------- printers


class CalcpadPrinter(sympy.printing.str.StrPrinter):
    """CalcPad syntax: ^ for powers, sqrt, ln, π, e."""

    def _print_Pow(self, expr, rational=False):
        b, ex = expr.as_base_exp()
        if ex == S.Half:
            return f"sqrt({self._print(b)})"
        if ex == -S.Half:
            return f"1/sqrt({self._print(b)})"
        if ex.is_Rational and ex.q == 3 and ex.p == 1:
            return f"cbrt({self._print(b)})"
        if ex.is_negative and ex.is_Number:
            inner = self._print(b ** (-ex))
            return f"1/{inner}" if (b ** (-ex)).is_Atom or (-ex) == 1 else f"1/({inner})"
        bs = self.parenthesize(b, sympy.printing.precedence.PRECEDENCE["Pow"], strict=False)
        if not (b.is_Atom and not (b.is_Number and b.is_negative)):
            bs = f"({self._print(b)})"
        es = self._print(ex)
        if not (ex.is_Integer and ex >= 0) and not ex.is_Symbol:
            es = f"({es})"
        return f"{bs}^{es}"

    def _print_log(self, expr):
        return f"ln({self._print(expr.args[0])})"

    def _print_Abs(self, expr):
        return f"abs({self._print(expr.args[0])})"

    def _print_Pi(self, expr):
        return "π"

    def _print_Exp1(self, expr):
        return "e"

    def _print_exp(self, expr):
        return f"exp({self._print(expr.args[0])})"

    def _print_Rational(self, expr):
        return f"{expr.p}/{expr.q}" if expr.q != 1 else str(expr.p)


def merge_num_sqrt(e):
    """sqrt(2)*sqrt(E/C) → sqrt(2*E/C) (valid for every complex value: a
    positive real factor doesn't change the argument). For display only."""
    if e.is_Atom:
        return e
    args = [merge_num_sqrt(a) for a in e.args]
    if e.is_Mul:
        nums = [f for f in args if f.is_Pow and f.exp == S.Half and f.base.is_Rational and f.base > 0]
        roots = [f for f in args if f.is_Pow and f.exp == S.Half and not f.base.is_Number]
        if len(nums) == 1 and len(roots) == 1:
            rest = [f for f in args if f is not nums[0] and f is not roots[0]]
            merged = sympy.Pow(sympy.Mul(nums[0].base, roots[0].base), S.Half, evaluate=False)
            return sympy.Mul(*rest, merged, evaluate=False) if rest else merged
    try:
        return e.func(*args, evaluate=False)
    except TypeError:
        return e.func(*args)


def to_calcpad(e):
    return CalcpadPrinter().doprint(merge_num_sqrt(e)).replace("**", "^")


def esc(s):
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("'", "&#39;")


def name_html(n):
    if "_" in n:
        head, sub = n.split("_", 1)
        return f"<var>{esc(head)}</var><sub>{esc(sub)}</sub>"
    return f"<var>{esc(n)}</var>"


PREC = {"add": 1, "mul": 2, "pow": 3, "atom": 4}


def prec(e):
    if e.is_Add:
        return 1
    if e.is_Mul or (e.is_Rational and e.q != 1) or (e.is_Number and e.is_negative):
        return 2
    if e.is_Pow:
        return 3
    return 4


def par(e, level):
    h = html(e)
    return f"( {h} )" if prec(e) < level else h


def html(e):
    if e.is_Symbol:
        return name_html(e.name)
    if e is S.Pi:
        return "π"
    if e is S.Exp1:
        return "<i>e</i>"
    if e is S.ImaginaryUnit:
        return "i"
    if e.is_Integer:
        return str(e)
    if e.is_Rational:
        return f'<span class="dvc">{abs(e.p)}<span class="dvl"></span>{e.q}</span>' if e.p > 0 else f'-<span class="dvc">{abs(e.p)}<span class="dvl"></span>{e.q}</span>'
    if e.is_Number:
        return str(e)
    if e.is_Add:
        terms = e.as_ordered_terms()
        out = html(terms[0])
        for t in terms[1:]:
            c, rest = t.as_coeff_Mul()
            if c.is_Number and c.is_negative:
                out += " − " + html(-t)
            else:
                out += " + " + html(t)
        return out
    if e.is_Mul or (e.is_Pow and e.exp.is_negative):
        c, _ = e.as_coeff_Mul()
        if c.is_Number and c.is_negative:
            return "-" + par(-e, 3)
        num, den = sympy.fraction(e)
        if den != 1:
            return f'<span class="dvc">{html(num)}<span class="dvl"></span>{html(den)}</span>'
        factors = e.as_ordered_factors()
        return " · ".join(par(f, 2) if not f.is_Add else f"( {html(f)} )" for f in factors)
    if e.is_Pow:
        b, ex = e.as_base_exp()
        if ex == S.Half:
            return f'<span class="o0"><span class="r">√</span>&hairsp;{html(b)}</span>'
        bh = html(b) if prec(b) == 4 else f"( {html(b)} )"
        return f"{bh}<sup>{html(ex)}</sup>"
    if isinstance(e, sympy.Abs):
        return f'<b class="b0">|</b>&hairsp;{html(e.args[0])}&hairsp;<b class="b0">|</b>'
    if isinstance(e, sympy.Function) or e.is_Function:
        name = {"log": "ln"}.get(type(e).__name__, type(e).__name__)
        args = "; ".join(html(a) for a in e.args)
        return f"<b>{esc(name)}</b> ( {args} ) "
    return esc(to_calcpad(e))


def html_d(e):
    return html(merge_num_sqrt(e))


def eq_html(lhs, rhs_html):
    return f'<span class="eq">{lhs} = {rhs_html}</span>'


def nonzero(d):
    """The condition d ≠ 0, or None when it always holds (e.g. exp(x) ≠ 0)."""
    c = sympy.Ne(d, 0)
    return c if isinstance(c, sympy.core.relational.Relational) else None


def cond_text(c):
    op = {"!=": "≠", ">=": "≥", ">": ">", "<=": "≤", "<": "<"}[c.rel_op]
    return f"{to_calcpad(c.lhs)} {op} {to_calcpad(c.rhs)}"


# ---------------------------------------------------------------- operations


def denominators(e):
    """Non-constant denominators of an expression, split into factors
    (U^2·I → U, I), so the conditions read "U ≠ 0"."""
    out = []
    for d in sympy.solvers.solvers.denoms(e):
        for f in sympy.Mul.make_args(sympy.factor(d)):
            if f.is_Pow and f.exp.is_positive:
                f = f.base
            if f.free_symbols and f not in out:
                out.append(f)
    return out


def real_conditions(sol):
    """Conditions for a real-valued result (square roots, logarithms)."""
    out = []
    for p in sol.atoms(sympy.Pow):
        if p.exp.is_Rational and p.exp.q % 2 == 0 and p.base.free_symbols and p.base.is_nonnegative is not True:
            out.append(sympy.Ge(p.base, 0, evaluate=False))
    for lg in sol.atoms(sympy.log):
        if lg.args[0].free_symbols and lg.args[0].is_positive is not True:
            out.append(sympy.Gt(lg.args[0], 0, evaluate=False))
    return out


def tidy(e):
    e = sympy.powsimp(sympy.cancel(e) if not e.has(sympy.Function) else e)
    s = sympy.simplify(e)
    return s if sympy.count_ops(s) <= sympy.count_ops(e) else e


def resolve(text, env):
    """A label of an algebra block (eq1) → its (lhs, rhs); None for plain text."""
    t = text.strip()
    if env is None or t not in env:
        return None
    eqs = env[t]
    if len(eqs) != 1:
        raise ParseError(f"{t} has {len(eqs)} solutions; give the one you want its own line (e.g. eq9: {to_calcpad(eqs[0][0])} = ...)")
    return eqs[0]


def sides_of(text, env, need_equation=False):
    r = resolve(text, env)
    if r is not None:
        if need_equation and r[1] is None:
            raise ParseError(f"{text.strip()} is an expression, not an equation")
        return r
    if text.count("=") == 1:
        lt, rt = text.split("=")
        return parse(lt), parse(rt)
    if "=" in text:
        raise ParseError('at most one "=" is allowed')
    if need_equation:
        if env is not None and re.fullmatch(r"[^\W\d]\w*", text.strip()):
            raise ParseError(f"{text.strip()} is not a label defined above in this algebra block")
        raise ParseError('the equation needs exactly one "="')
    return parse(text), None


def op_solve(arg, env=None):
    m = re.match(r"^(.*)\bfor\s+([^\W\d][\w′″]*)\s*$", arg.strip(), re.S | re.U)
    if not m:
        raise ParseError('write "#solve <equation> for <variable>", e.g. #solve U = R*I for R')
    eq_text, target = m.group(1).strip(), m.group(2)
    lhs, rhs = sides_of(eq_text, env, need_equation=True)
    x = sympy.Symbol(target)
    f = lhs - rhs
    if x not in (lhs.free_symbols | rhs.free_symbols):
        raise ParseError(f"{target} does not occur in the equation")
    res = {"ok": True, "items": [], "conditions": [], "notes": []}
    if x not in f.free_symbols and sympy.simplify(f) != 0:
        res["notes"].append(f"{target} cancels out and the remaining equation is false: no solution.")
        res["display"] = f"No solution for {name_html(target)}"
        return res
    if sympy.simplify(f) == 0:
        res["notes"].append(f"The equation holds for every value of {target} (identity): infinitely many solutions.")
        res["display"] = f"{name_html(target)}: any value (identity)"
        return res
    try:
        sols = sympy.solve(sympy.Eq(lhs, rhs), x, dict=False)
    except NotImplementedError:
        sols = None
    if sols is None or (not sols and not isinstance(sympy.solveset(sympy.Eq(lhs, rhs), x), sympy.sets.sets.EmptySet)):
        raise ParseError(f"no closed-form solution for {target} was found (the equation may still have numerical solutions; use $Root)")
    # Drop values that make a denominator of the equation zero.
    eq_dens = denominators(f)
    valid = []
    for s in sols:
        bad = any(sympy.simplify(d.subs(x, s)) == 0 for d in eq_dens)
        if not bad:
            valid.append(tidy(s))
    if not valid:
        res["notes"].append(f"The equation has no solution for {target}.")
        res["display"] = f"No solution for {name_html(target)}"
        return res
    conds = []
    for d in eq_dens:
        if x not in d.free_symbols and nonzero(d) is not None:
            conds.append(nonzero(d))
    for s in valid:
        for d in denominators(s):
            if nonzero(d) is not None:
                conds.append(nonzero(d))
    real = []
    for s in valid:
        real += real_conditions(s)
    seen = []
    for c in conds:
        t = cond_text(c)
        if t not in seen:
            seen.append(t)
    res["conditions"] = seen
    rseen = []
    for c in real:
        t = cond_text(c)
        if t not in rseen and t not in seen:
            rseen.append(t)
    if rseen:
        res["notes"].append("Real-valued only if " + ", ".join(rseen) + ".")
    lhs_html = name_html(target)
    shown, used = [], set()
    for i, s in enumerate(valid):
        if i in used:
            continue
        pair = next((j for j in range(i + 1, len(valid)) if j not in used and sympy.simplify(valid[j] + s) == 0), None)
        if pair is not None:
            used.add(pair)
            pos = s if not (s.as_coeff_Mul()[0].is_negative) else valid[pair]
            shown.append(eq_html(lhs_html, "±" + html_d(pos)))
        else:
            shown.append(eq_html(lhs_html, html_d(s)))
    for s in valid:
        res["items"].append({"calcpad": f"{target} = {to_calcpad(s)}", "html": eq_html(lhs_html, html_d(s))})
    if len(valid) > 1:
        res["notes"].insert(0, f"{len(valid)} solutions")
    res["display"] = " &ensp; ".join(shown)
    res["_eqs"] = [(x, v) for v in valid]
    return res


def op_transform(kind, arg, env=None):
    lhs, rhs = sides_of(arg, env)
    sides = [lhs] if rhs is None else [lhs, rhs]
    fn = {"simplify": sympy.simplify, "expand": sympy.expand, "factor": sympy.factor}[kind]
    out = [fn(s) for s in sides]
    calc = " = ".join(to_calcpad(o) for o in out)
    h = " = ".join(html_d(o) for o in out)
    res = {"ok": True, "items": [{"calcpad": calc, "html": f'<span class="eq">{h}</span>'}], "conditions": [], "notes": []}
    dens = []
    for s in sides:
        for d in denominators(s):
            if nonzero(d) is None:
                continue
            t = cond_text(nonzero(d))
            if t not in dens:
                dens.append(t)
    res["conditions"] = dens
    res["display"] = f'<span class="eq">{h}</span>'
    res["_eqs"] = [(out[0], out[1] if len(out) > 1 else None)]
    return res


def op_define(text):
    """An equation or expression as written (algebra blocks, formula display)."""
    lhs, rhs = sides_of(text, None)
    parts = [lhs] if rhs is None else [lhs, rhs]
    h = " = ".join(html_d(p) for p in parts)
    calc = " = ".join(to_calcpad(p) for p in parts)
    return {"ok": True, "items": [{"calcpad": calc, "html": f'<span class="eq">{h}</span>'}], "conditions": [], "notes": [], "display": f'<span class="eq">{h}</span>', "_eqs": [(lhs, rhs)]}


def op_substitute(arg, env):
    m = re.match(r"^\s*(\S+)\s+into\s+(\S+)\s*$", arg)
    if not m:
        raise ParseError('write "#substitute eqA into eqB" (eqA must have the form x = ...)')
    a, b = m.group(1), m.group(2)
    if env is None or a not in env or b not in env:
        missing = a if env is None or a not in env else b
        raise ParseError(f"{missing} is not a label defined above in this algebra block")
    sym, val = resolve(a, env)
    if not sym.is_Symbol or val is None:
        raise ParseError(f"{a} must have the form x = ... (one variable on the left)")
    out = []
    for lhs, rhs in env[b]:
        out.append((lhs.subs(sym, val), None if rhs is None else rhs.subs(sym, val)))
    items, shown = [], []
    for lhs, rhs in out:
        parts = [lhs] if rhs is None else [lhs, rhs]
        h = " = ".join(html_d(p) for p in parts)
        items.append({"calcpad": " = ".join(to_calcpad(p) for p in parts), "html": f'<span class="eq">{h}</span>'})
        shown.append(f'<span class="eq">{h}</span>')
    conds = []
    for lhs, rhs in out:
        for side in (lhs, rhs):
            if side is None:
                continue
            for d in denominators(side):
                c = nonzero(d)
                if c is not None and cond_text(c) not in conds:
                    conds.append(cond_text(c))
    return {"ok": True, "items": items, "conditions": conds, "notes": [], "display": " &ensp; ".join(shown), "_eqs": out}


LABEL = re.compile(r"^([^\W\d]\w*)\s*:\s*(.*)$", re.S | re.U)
BLOCK_DIRECTIVE = re.compile(r"^#(solve|simplify|expand|factor|substitute)\b(.*)$", re.I | re.S)


def handle_block(lines):
    """Lines of an #algebra block, in order; labels (eq1:) name results."""
    env, out = {}, []
    for raw in lines:
        t = raw.strip()
        if not t or t[0] in "'\"":
            out.append({"ok": True, "op": "text"})
            continue
        m = LABEL.match(t) if not t.startswith("#") else None
        label, body = (m.group(1), m.group(2).strip()) if m else (None, t)
        res = {"ok": False}
        try:
            signal.alarm(TIME_LIMIT)
            if label and label in env:
                raise ParseError(f"label {label} is used twice in this block")
            if body.startswith("#"):
                dm = BLOCK_DIRECTIVE.match(body)
                if not dm:
                    raise ParseError(f"{body.split()[0]} can't be used in an algebra block (use #solve, #substitute, #simplify, #expand, #factor)")
                kind, arg = dm.group(1).lower(), dm.group(2)
                if kind == "solve":
                    res = op_solve(arg, env)
                elif kind == "substitute":
                    res = op_substitute(arg, env)
                else:
                    res = op_transform(kind, arg, env)
                res["op"] = kind
            else:
                res = op_define(body)
                res["op"] = "equation"
            eqs = res.pop("_eqs", [])
            if label:
                if eqs:
                    env[label] = eqs
                res["display"] = f"<b>{esc(label)}:</b> {res.get('display', '')}"
            res["label"] = label or ""
        except ParseError as e:
            res = {"ok": False, "error": str(e), "label": label or ""}
        except TimeoutError:
            res = {"ok": False, "error": f"took longer than {TIME_LIMIT} s and was stopped", "label": label or ""}
        except Exception as e:
            res = {"ok": False, "error": f"not supported by the algebra engine ({type(e).__name__}: {e})", "label": label or ""}
        finally:
            signal.alarm(0)
        out.append(res)
    return out


DIRECTIVE = re.compile(r"^\s*#(solve|simplify|expand|factor)\b(.*)$", re.I | re.S)


def handle(req):
    if "block" in req:
        return {"ok": True, "lines": handle_block(req["block"])}
    if "render" in req:
        try:
            r = op_define(req["render"])
            r.pop("_eqs", None)
            return r
        except Exception as e:
            return {"ok": False, "error": str(e)}
    line = req.get("line", "")
    m = DIRECTIVE.match(line)
    if not m:
        return {"ok": False, "error": "not a symbolic directive"}
    kind, arg = m.group(1).lower(), m.group(2)
    try:
        signal.alarm(TIME_LIMIT)
        res = op_solve(arg) if kind == "solve" else op_transform(kind, arg)
        res.pop("_eqs", None)
        res["op"] = kind
        return res
    except ParseError as e:
        return {"ok": False, "op": kind, "error": str(e)}
    except TimeoutError:
        return {"ok": False, "op": kind, "error": f"the symbolic calculation took longer than {TIME_LIMIT} s and was stopped"}
    except ZeroDivisionError:
        return {"ok": False, "op": kind, "error": "division by zero"}
    except Exception as e:  # SymPy limitations: report, never crash
        return {"ok": False, "op": kind, "error": f"not supported by the algebra engine ({type(e).__name__}: {e})"}
    finally:
        signal.alarm(0)


def _alarm(signum, frame):
    raise TimeoutError()


def main():
    if hasattr(signal, "SIGALRM"):
        signal.signal(signal.SIGALRM, _alarm)
    else:  # Windows: no alarm
        signal.alarm = lambda s: None
    try:
        reqs = json.loads(sys.stdin.read() or "[]")
    except json.JSONDecodeError as e:
        print(json.dumps([{"ok": False, "error": f"bad request: {e}"}]))
        return
    out = [handle(r) for r in reqs]
    sys.stdout.write(json.dumps(out, ensure_ascii=False))


if __name__ == "__main__":
    main()
