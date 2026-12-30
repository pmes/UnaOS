#!/usr/bin/env python3
"""shread.py: reads a bash script and yields every simple command in it, with file:line, function, and guards.

A lexer, not a grep: it enters $(...), `...`, <(...), >(...), "..." and unquoted here-documents, and it does not
enter comments, '...' or quoted here-documents. Used by inventory.py. Standard library only.
"""
import bisect, re

KEEP = {'then', 'do', 'else', '!', '{', 'time', 'while', 'until', 'if', 'elif'}
ENDS = {'fi', 'done', 'esac', '}'}


class Cmd:
    __slots__ = ('line', 'func', 'words', 'assigns', 'guards', 'chain', 'heredoc', 'herestr', 'depth', 'piped', 'pos')

    def __init__(s, **k):
        for n in s.__slots__:
            setattr(s, n, k.get(n))


class Reader:
    def __init__(s, src, line0=1, func='', feats=None):
        s.t, s.i, s.n, s.line0 = src, 0, len(src), line0
        s.nl = [m.start() for m in re.finditer('\n', src)]
        s.cmds, s.func, s.docs, s.guards, s.depth = [], func, [], [], 0
        s.feats = feats if feats is not None else {}
        s.funcs = {}

    def line(s, p=None):
        return s.line0 + bisect.bisect_left(s.nl, s.i if p is None else p)

    def feat(s, k):
        s.feats.setdefault(k, []).append(s.line())

    # ---- words -------------------------------------------------------------------------------------------------
    def sub(s, close):
        """s.i is just past the opener of a nested command list; reads to `close`."""
        saved = (s.guards, s.depth, s.func)
        s.guards, s.depth = list(s.guards), s.depth + 1
        s.lst(close)
        s.guards, s.depth, s.func = saved

    def dollar(s):
        t = s.t
        if t.startswith('$((', s.i):
            d, s.i = 2, s.i + 3
            while d and s.i < s.n:
                c = t[s.i]
                if t.startswith('$(', s.i) or c == '`':
                    s.expand()
                    continue
                d += (c == '(') - (c == ')')
                s.i += 1
        elif t.startswith('$(', s.i):
            s.i += 2
            s.sub(')')
        elif t.startswith('${', s.i):
            m = re.compile(r'\$\{(!?)([A-Za-z_0-9]+|[@*#?$!-])?(\[[^\]]*\])?(//?|:[0-9 (\-$]|\^\^?|,,?|##?|%%?)?').match(t, s.i)
            if m:
                if m.group(1):
                    s.feat('${!indirect}')
                if m.group(3):
                    s.feat('array use ${a[..]}')
                op = m.group(4) or ''
                if op.startswith('/'):
                    s.feat('${v/pat/rep}')
                if re.match(r':[0-9 (]|:\$', op):
                    s.feat('${v:off:len}')
                if op[:1] in '^,' and op:
                    s.feat('${v^^}/${v,,}')
            s.i += 2
            while s.i < s.n and t[s.i] != '}':
                s.piece(True)
            s.i += 1
        elif t.startswith("$'", s.i):
            s.feat("$'...'")
            s.i += 2
            while t[s.i] != "'":
                s.i += 2 if t[s.i] == '\\' else 1
            s.i += 1
        else:
            s.i += 1

    def expand(s):
        if s.t[s.i] == '`':
            s.i += 1
            s.sub('`')
        else:
            s.dollar()

    def dq(s):
        s.i += 1
        while s.i < s.n and s.t[s.i] != '"':
            c = s.t[s.i]
            if c == '\\':
                s.i += 2
            elif c in '$`':
                s.expand()
            else:
                s.i += 1
        s.i += 1

    def piece(s, inbrace=False):
        c = s.t[s.i]
        if c == '\\':
            s.i += 2
        elif c == "'":
            s.i = s.t.index("'", s.i + 1) + 1
        elif c == '"':
            s.dq()
        elif c in '$`':
            s.expand()
        else:
            s.i += 1

    def word(s):
        b = s.i
        while s.i < s.n:
            c = s.t[s.i]
            if c in ' \t\n;&|)<>':
                break
            if c == '`' and s.closer == '`':
                break
            if c == '(':
                if s.t[s.i - 1:s.i] == '=' and re.match(r'[A-Za-z_]\w*(\[[^\]]*\])?\+?=$', s.t[b:s.i]):
                    s.feat('array a=(..)')
                    s.i += 1
                    s.array()
                    continue
                if s.t[s.i - 1] in '?*+@!' and s.i > b:
                    s.feat('extglob')
                    d = 0
                    while True:
                        d += (s.t[s.i] == '(') - (s.t[s.i] == ')')
                        s.i += 1
                        if not d:
                            break
                    continue
                break
            s.piece()
        return s.t[b:s.i]

    def array(s):
        while s.i < s.n:
            c = s.t[s.i]
            if c == ')':
                s.i += 1
                return
            if c in ' \t\n':
                s.nlskip() if c == '\n' else None
                s.i += (c != '\n')
            elif c == '#':
                s.comment()
            elif c in '<>' and s.t.startswith('(', s.i + 1):
                s.feat('<(..) >(..)')
                s.i += 2
                s.sub(')')
            elif c in ';&|<>(':
                s.i += 1
            else:
                s.word()

    def comment(s):
        e = s.t.find('\n', s.i)
        s.i = s.n if e < 0 else e

    def nlskip(s):
        """At a newline: step over it and read the pending here-documents."""
        s.i += 1
        docs, s.docs = s.docs, []
        for cmd, tag, quoted, dash in docs:
            b = s.i
            while True:
                e = s.t.find('\n', s.i)
                e = s.n if e < 0 else e
                ln = s.t[s.i:e]
                if (ln.lstrip('\t') if dash else ln) == tag or e >= s.n:
                    break
                s.i = e + 1
            body, l0 = s.t[b:s.i], s.line(b)
            s.i = min(e + 1, s.n)
            cmd.heredoc = (l0, body)
            if not quoted:
                r = Reader(body, l0, s.func, s.feats)
                r.guards, r.depth, r.closer = list(s.guards), s.depth + 1, None
                while r.i < r.n:
                    c = r.t[r.i]
                    if c == '\\':
                        r.i += 2
                    elif c in '$`':
                        r.expand()
                    else:
                        r.i += 1
                s.cmds += r.cmds

    # ---- commands ----------------------------------------------------------------------------------------------
    closer = None

    def lst(s, close=None):
        outer, s.closer = s.closer, close
        t = s.t
        stack = []          # 'if','case','brace','loop'
        cmd, cstart, chain0, piped, casepat = None, True, None, False, False
        condstart = {}

        def flush():
            nonlocal cmd, cstart
            if cmd and (cmd.words or cmd.assigns):
                s.cmds.append(cmd)
            cmd, cstart = None, True

        while s.i < s.n:
            c = t[s.i]
            if close and c == close and not casepat:
                flush()
                s.i += 1
                break
            if casepat:
                if c in ' \t':
                    s.i += 1
                    continue
                if c == '\n':
                    s.nlskip()
                    continue
                if c == '#':
                    s.comment()
                    continue
                if re.compile(r'esac(?=[\s;)&|]|$)').match(t, s.i):
                    s.i += 4
                    casepat = False
                    stack.pop()
                    s.guards.pop()
                    cstart = False
                    continue
                b = s.i
                if c == '(':
                    s.i += 1
                while t[s.i] != ')':
                    s.piece()
                s.guards[-1] = 'case %s in %s' % (s.guards[-1][5:].split(' in ')[0], t[b:s.i].strip())
                s.i += 1
                casepat, cstart, chain0 = False, True, None
                continue
            if c in ' \t':
                s.i += 1
                continue
            if t.startswith('\\\n', s.i):
                s.i += 2
                continue
            if c == '\n':
                flush()
                s.nlskip()
                chain0, piped = None, False
                continue
            if c == '#':
                s.comment()
                continue
            if c in ';&|':
                if t.startswith((';;&', ';;', ';&'), s.i) and stack and stack[-1] == 'case':
                    flush()
                    s.i += 3 if t.startswith(';;&', s.i) else 2
                    casepat, chain0, piped = True, None, False
                    continue
                if t.startswith('&>', s.i):
                    s.feat('&> redirect')
                    s.i += 3 if t.startswith('&>>', s.i) else 2
                    continue
                flush()
                if t.startswith(('&&', '||'), s.i):
                    s.i += 2
                    piped = False
                elif c == '|':
                    if t.startswith('|&', s.i):
                        s.feat('|&')
                        s.i += 1
                    s.i += 1
                    piped = True
                else:
                    s.i += 1
                    chain0, piped = None, False
                continue
            if c in '<>':
                if t.startswith(('<(', '>('), s.i):
                    s.feat('<(..) >(..)')
                    b = s.i
                    s.i += 2
                    s.sub(')')
                    if cmd:
                        cmd.words.append(t[b:s.i])
                    continue
                if cmd is None:
                    cmd = Cmd(line=s.line(), func=s.func, words=[], assigns=[], guards=list(s.guards), chain='', depth=s.depth, piped=piped, pos=s.i)
                if t.startswith('<<<', s.i):
                    s.feat('<<< here-string')
                    s.i += 3
                    while t[s.i] in ' \t':
                        s.i += 1
                    cmd.herestr = s.word()
                    continue
                if t.startswith('<<', s.i):
                    s.i += 2
                    dash = t[s.i] == '-'
                    s.i += dash
                    while t[s.i] in ' \t':
                        s.i += 1
                    w = s.word()
                    s.feats.setdefault('(posix) << here-document', []).append(s.line())
                    s.docs.append((cmd, re.sub(r'[\'"\\]', '', w), bool(re.search(r'[\'"\\]', w)), dash))
                    continue
                s.i += 1
                while t[s.i] in '>&|<':
                    s.i += 1
                while t[s.i] in ' \t':
                    s.i += 1
                if t.startswith(('<(', '>('), s.i):
                    s.feat('<(..) >(..)')
                    s.i += 2
                    s.sub(')')
                else:
                    s.word()
                continue
            if c == '(':
                if cstart and cmd is None and t.startswith('((', s.i):
                    s.feat('(( )) command')
                    d = 0
                    while True:
                        if t.startswith('$(', s.i) and not t.startswith('$((', s.i):
                            s.expand()
                            continue
                        d += (t[s.i] == '(') - (t[s.i] == ')')
                        s.i += 1
                        if not d:
                            break
                    continue
                if cmd is None:
                    s.i += 1
                    if chain0 is None:
                        chain0 = s.i
                    s.sub(')')
                    s.closer = close
                    cstart = False
                    continue
                s.i += 1
                continue
            if c == ')':
                s.i += 1
                continue
            # a word
            b, ln = s.i, s.line()
            if m := re.compile(r'(\d+|\{\w+\})(?=[<>])').match(t, s.i):
                s.i = m.end()
                continue
            if cmd is None and (m := re.compile(r'(?:function\s+)?([A-Za-z_][\w-]*)\s*\(\)\s*').match(t, s.i)):
                s.i = m.end()
                while t[s.i] in ' \t\n':
                    s.i += 1
                if t[s.i] in '{(':
                    old, s.func = s.func, m.group(1)
                    sg, s.guards = s.guards, []
                    op = t[s.i]
                    s.i += 1
                    s.sub('}' if op == '{' else ')') if op == '(' else s.body()
                    s.funcs.setdefault(s.func, []).append((ln, s.line(s.i - 1)))
                    s.func, s.guards = old, sg
                    s.closer = close
                    cstart = False
                continue
            if cmd is None and t.startswith('[[', s.i) and t[s.i + 2] in ' \t\n':
                if chain0 is None:
                    chain0 = s.i
                s.feat('[[ ]]')
                s.i += 2
                while not (t.startswith(']]', s.i) and t[s.i - 1] in ' \t\n'):
                    if t.startswith('=~', s.i):
                        s.feat('[[ =~ ]]')
                    s.piece()
                s.i += 2
                cstart = False
                continue
            w = s.word()
            if not w:
                raise SyntaxError('line %d: stuck at %r' % (ln, t[s.i:s.i + 40]))
            if cmd is None and w in KEEP | ENDS | {'case', 'for', 'select', 'in'}:
                if w in ('if', 'while', 'until'):
                    stack.append('if' if w == 'if' else 'loop')
                    condstart[len(stack)] = s.i
                    s.guards.append(w + ' ...')
                elif w == 'elif':
                    condstart[len(stack)] = s.i
                    s.guards[-1] = 'elif ...'
                elif w in ('then', 'do'):
                    k = condstart.pop(len(stack), None)
                    if k is not None:
                        s.guards[-1] = s.guards[-1].split(' ')[0] + ' ' + ' '.join(t[k:b].split()).rstrip('; ')
                elif w == 'else':
                    s.guards[-1] = 'else of: ' + s.guards[-1]
                elif w in ('fi', 'done'):
                    stack.pop()
                    s.guards.pop()
                elif w == '{':
                    stack.append('brace')
                    s.guards.append('{ after: %s' % ' '.join(t[chain0:b].split())[-160:] if chain0 is not None else '')
                elif w == '}':
                    if not stack:
                        break
                    stack.pop()
                    s.guards.pop()
                elif w == 'case':
                    while t[s.i] in ' \t':
                        s.i += 1
                    v = s.word()
                    while not re.compile(r'\s+in\b').match(t, s.i):
                        s.i += 1
                    s.i = re.compile(r'\s+in\b').match(t, s.i).end()
                    stack.append('case')
                    s.guards.append('case %s in ' % v)
                    casepat = True
                elif w in ('for', 'select'):
                    stack.append('loop')
                    while t[s.i] in ' \t':
                        s.i += 1
                    if t.startswith('((', s.i):
                        s.feat('for (( ))')
                        d = 0
                        while True:
                            d += (t[s.i] == '(') - (t[s.i] == ')')
                            s.i += 1
                            if not d:
                                break
                        s.guards.append('for (( ))')
                    else:
                        fs = s.i
                        while t[s.i] not in ';\n':
                            if t.startswith('\\\n', s.i):
                                s.i += 2
                            elif t[s.i] in ' \t':
                                s.i += 1
                            else:
                                s.word()
                        s.guards.append('for ' + ' '.join(t[fs:s.i].split())[:120])
                if w not in ENDS:
                    chain0 = None if w != '!' else chain0
                    cstart = True
                continue
            if chain0 is None:
                chain0 = b
            if cmd is None:
                cmd = Cmd(line=ln, func=s.func, words=[], assigns=[], guards=[g for g in s.guards if g], depth=s.depth, piped=piped, pos=b,
                          chain=' '.join(t[chain0:b].split())[-200:])
            if not cmd.words and re.match(r'[A-Za-z_]\w*(\[.*\])?\+?=', w):
                cmd.assigns.append(w)
                if re.match(r'\w+(\[[^\]]*\])?\+=', w):
                    s.feat('+= append')
            else:
                if not cmd.words:
                    cmd.line = ln
                cmd.words.append(w)
        else:
            flush()
        flush()
        s.closer = outer

    def body(s):
        """A function's { ... } body: lst() breaks at the unmatched }."""
        saved = (s.depth,)
        s.lst(None)
        s.depth, = saved


def read(path):
    r = Reader(open(path, encoding='utf-8', errors='surrogateescape').read())
    r.lst()
    if r.i < r.n:
        raise SyntaxError('%s: stopped at line %d' % (path, r.line()))
    r.cmds.sort(key=lambda c: c.pos)
    return r
