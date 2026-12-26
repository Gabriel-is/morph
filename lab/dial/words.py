"""What Morph knows about Ukrainian words, from Slava's lists (read only, never copied here).

SLAVA=~/code/slava/slava-corpus  $SLAVA/.venv/bin/python -B words.py mac|haiku|list
mac:   reads read.swift's sentences, gives phrases to swap, and which phrases it still needs translated.
haiku: reads {id, en, uk, at, end, words} picks, words being read.swift's for that paragraph; keeps those that fit.
list:  the words a learner may know, for a model's instructions.
"""
import csv, json, os, re, sys
from collections import Counter
import pymorphy3

V = os.path.expanduser(os.environ.get('SLAVA', '~/code/slava/slava-corpus')) + '/vocab/'
morph = pymorphy3.MorphAnalyzer(lang='uk')
GLOSS = json.load(open(V + 'glossary.json'))['entries']
RANK = {r['lemma']: (int(r['rank']), r['pos']) for r in csv.DictReader(open(V + 'sternenko_lemmas.csv'))}
LIKELY = set(open(V + 'duolingo_likely.txt').read().split('\n')) - {''}
POSSIBLE = set(open(V + 'duolingo_possible.txt').read().split('\n')) - {''}
SMALL = {'NOUN', 'ADJF', 'ADVB', 'NUMR'}
CASES = {'nomn': 'the dictionary form, for who or what does it', 'gent': '“of” form (genitive)', 'datv': '“to” or “for” form (dative)',
         'accs': 'the form for what it’s done to (accusative)', 'ablt': '“with” or “by” form (instrumental)', 'loct': '“in” or “on” form (locative)'}
WORD = re.compile(r"[а-яіїєґ]+(?:['’ʼ-][а-яіїєґ]+)*", re.I)
# Which forms can follow each preposition.
AFTER = {w: set(c.split()) for ws, c in {
    'у в на по': 'loct accs', 'з із зі': 'gent ablt accs', 'за': 'gent ablt accs', 'під': 'ablt accs', 'між': 'ablt gent', 'над перед': 'ablt', 'при': 'loct',
    'про через крізь': 'accs', 'біля для після до від без серед проти навколо протягом крім близько поблизу поза щодо замість понад': 'gent accs', 'завдяки': 'datv'}.items() for w in ws.split()}
# What a Ukrainian ending can say without a preposition where English needs one.
ALONE = {'of': {'gent'}, 'with': {'ablt'}, 'by': {'ablt'}, 'to': {'datv'}, 'for': {'datv'}}
# Little words that belong to the noun after them.
OWN = {'my': 'мій свій', 'your': 'твій ваш свій', 'his': 'його свій він', 'her': 'її свій вона', 'its': 'його її свій він вона воно', 'our': 'наш свій', 'their': 'їх їхній свій вони',
       'this': 'цей', 'that': 'той цей', 'these': 'цей', 'those': 'той', 'every': 'кожний кожен', 'each': 'кожний кожен', 'all': 'весь увесь', 'some': 'деякий якийсь', 'another': 'інший', 'other': 'інший', 'many': 'багато', 'two': 'два', 'three': 'три', 'both': 'обидва'}
THING = {'Noun', 'PlaceName'}
BE = {'be', 'become', 'remain'}


def level(lemma):
    """1 likely known, 2 maybe, 3 common in what they watch, 4 in the glossary, 5 not in any list."""
    if lemma in LIKELY: return 1
    if lemma in POSSIBLE: return 2
    if RANK.get(lemma, (9999,))[0] <= 1000: return 3
    return 4 if lemma in GLOSS else 5


def every_reading(w):
    """Every way to read the word, best first."""
    w = w.lower().replace('’', "'").replace('ʼ', "'")
    return [p for p in morph.parse(w) if p.is_known] or morph.parse(w)[:1]


def readings(w):
    """Without the surnames ("кохана" is also "of Kokhan") for a word in small letters, and without the fish called "кілька" (a few)."""
    ps = every_reading(w)
    small = w[:1].islower()
    return [p for p in ps if not (small and {'Surn', 'Name', 'Patr'} & {str(g) for g in p.tag.grammemes}) and not (p.normal_form == 'кілька' and p.tag.POS == 'NOUN')] or ps


def agree(ws):
    """The (case, number) readings under which the words fit together; None when they can't."""
    prep = ws[0].lower() if len(ws) > 1 and ws[0].lower() in AFTER else None
    fits = None
    for w in ws[1:] if prep else ws:
        mine = set()
        for p in readings(w):
            t = p.tag
            if t.POS in ('NOUN', 'ADJF', 'NPRO'): mine.add((str(t.case), str(t.number), None if t.number == 'plur' or not t.gender else str(t.gender)))
            elif t.POS == 'ADVB': mine.add(('*', '*', None))
        same = lambda a, b: a[0] == b[0] and a[1] == b[1] and (a[2] == b[2] or None in (a[2], b[2]))
        fits = mine if fits is None else {a if a[2] else b for a in fits for b in mine if '*' in a[:1] + b[:1] or same(a, b)}
    # What's done to a living "he" looks like the "of" form: великого собаку, not великий собаку.
    rest = [readings(w) for w in ws]
    if fits and any(r[0].tag.POS == 'NOUN' and r[0].tag.animacy == 'anim' for r in rest) and any(r[0].tag.POS == 'ADJF' and any(p.tag.case == 'nomn' for p in r) for r in rest):
        fits = {f for f in fits if not (f[0] == 'accs' and f[2] == 'masc')}
    if prep: fits = {f for f in fits or () if f[0] in AFTER[prep]}
    return fits or None


def explain(w, want=None, cases=None):
    ps = readings(w)
    if want: ps = [p for p in ps if p.normal_form in want] or ps
    p = next((p for p in ps if cases and p.tag.case in cases), ps[0])
    n = p.normal_form
    g = GLOSS.get(n, {})
    # Known under any reading is known: "його" is its own word and a form of "він".
    easy = min(level(p.normal_form) for p in ps)
    out = {'form': w, 'word': n, 'stressed': g.get('stressed', n), 'gloss': g.get('gloss', ''), 'level': easy, 'kind': str(p.tag.POS)}
    if p.tag.POS in ('NOUN', 'ADJF') and p.tag.case in CASES:
        out['why'] = CASES[p.tag.case] + (', plural' if p.tag.number == 'plur' else '')
    return out


def means(lemma, english):
    """Whether the glossary gives this English word, on its own, as a meaning."""
    if lemma in OWN.get(english, '').split(): return True
    text = re.sub(r'\([^)]*\)', ' ', '; '.join(GLOSS.get(lemma, {}).get('glosses', [])[:4]).lower())
    return any(re.sub(r'^(to|a|an|the) ', '', part.strip(' .')) == english for part in re.split(r'[;,/]', text))


def phrases(ws):
    """English stretches that stand on their own: [preposition] [the] [adjectives] nouns, or one adverb."""
    i = 0
    while i < len(ws):
        a = i
        prep = ws[i]['tag'] == 'Preposition'
        if prep: i += 1
        if i < len(ws) and ws[i]['text'].lower() in ('the', 'a', 'an'): i += 1
        b = i
        while i < len(ws) and (ws[i]['tag'] == 'Adjective' or i == b == a + prep and ws[i]['text'].lower() in OWN): i += 1
        n = i
        while i < len(ws) and ws[i]['tag'] in THING: i += 1
        before = ws[a - 1] if a else None
        after = ws[i] if i < len(ws) else None
        if i > n:
            # A word before or after can belong to the phrase: "his new", "two", "-based", "'s".
            loose = (before and before['tag'] in ('Determiner', 'Number', 'Adjective', 'Noun', 'Particle', 'Dash') or before and before['tag'] in ('PersonalName', 'OrganizationName') or
                     after and (after['tag'] in ('Dash', 'Particle', 'PersonalName', 'PlaceName', 'OrganizationName', 'Number') or after['text'] in ("'s", '’s', '-', '–')))
            # "the Declaration" of Independence is a name, and "the colonists'" isn't "the colonists".
            loose = loose or after and (after['text'][0] in "'’" or after['text'] == 'of' and any(w['text'][0].isupper() for w in ws[b:i]))
            if not loose: yield prep, ws[a:i], ws[b:i]
            continue
        if not prep and i == a and ws[i]['tag'] == 'Adverb': yield False, ws[i:i + 1], ws[i:i + 1]
        i = max(a + 1, b if prep else a + 1)


def own(w):
    return w['text'].lower() if w['text'].lower() in OWN else w['lemma'].lower()


why, need = Counter(), []


def mac(line):
    s = json.loads(line)
    toks = [(m.group(), m.start(), m.end()) for m in WORD.finditer(s['uk'])]
    lem = [{p.normal_form for p in readings(t[0])} for t in toks]
    pos = [readings(t[0])[0].tag.POS for t in toks]
    low = [own(w) for w in s['words']]
    for prep, whole, core in phrases(s['words']):
        if len(core) > 3: continue
        want = [own(w) for w in core]
        # Twice in the sentence: can't tell which is which.
        if any(low.count(w) > 1 for w in want): why['twice in the sentence'] += 1; continue
        hits = []
        for j in range(len(toks) - len(core) + 1):
            left = list(range(j, j + len(core)))
            for w in want:
                k = next((k for k in left if any(means(l, w) for l in lem[k])), None)
                if k is None: break
                left.remove(k)
            else: hits.append(j)
        name = ' '.join(w['text'] for w in whole)
        if not hits:
            # Not in the glossary: the phrase translated alone must be the same words, whatever their endings.
            if 'alone' not in s:
                need.append({'id': s['id'], 'text': name}); continue
            alone = [{p.normal_form for p in readings(m.group())} for m in WORD.finditer(s['alone'].get(name, '')) if m.group().lower() not in AFTER]
            if alone:
                core_n = len(alone)
                hits = [j for j in range(len(toks) - core_n + 1) if all(a & b for a, b in zip(alone, lem[j:j + core_n]))]
        else: core_n = len(core)
        if len(hits) != 1: why['no match' if not hits else 'two matches'] += 1; continue
        j, e = hits[0], hits[0] + core_n
        glued = j and s['uk'][toks[j - 1][2]:toks[j][1]].strip()
        after_prep = j and not glued and toks[j - 1][0].lower() in AFTER or j and not glued and pos[j - 1] == 'PREP'
        if after_prep:
            if not prep or toks[j - 1][0].lower() not in AFTER: why['a preposition only one of them has'] += 1; continue
            j -= 1
        elif j and pos[j - 1] in ('ADJF', 'NUMR') and not glued: why['part of a longer phrase'] += 1; continue
        run = [t[0] for t in toks[j:e]]
        between = s['uk'][toks[j][1]:toks[e - 1][2]]
        # The words must be next to each other, with nothing but spaces between.
        if between.count(' ') != len(run) - 1 or re.search(r'[,.;:()«»"]', between): continue
        if whole[0]['tag'] == 'Adverb':
            if pos[j] != 'ADVB': continue
            cases = None
        else:
            fits = agree(run)
            if not fits: why['endings disagree'] += 1; continue
            cases = {f[0] for f in fits}
            if not after_prep: cases &= slot(s['words'], whole, prep)
            if not cases: why['wrong form for the English'] += 1; continue
        why['kept'] += 1
        yield {'id': s['id'], 'at': whole[0]['at'], 'end': whole[-1]['end'], 'uk': between,
               'words': [explain(toks[k][0], [l for l in lem[k] if any(means(l, w) for w in want)], cases) for k in range(j, e)]}


def slot(ws, whole, prep):
    """The forms that fit this place in the English sentence."""
    if prep: return ALONE.get(whole[0]['text'].lower(), set())
    i = next(i for i, w in enumerate(ws) if w['at'] == whole[0]['at'])
    before = ws[i - 1] if i else None
    if not before or before['tag'] in ('SentenceTerminator', 'OpenQuote'): return {'nomn'}
    if before['tag'] == 'Verb': return {'nomn'} if before['lemma'].lower() in BE else {'accs'}
    if before['tag'] == 'Preposition': return set()
    after = ws[i + len(whole)] if i + len(whole) < len(ws) else None
    return {'nomn'} if after and after['tag'] == 'Verb' else set()


# The forms that can follow an English preposition left in place.
LEFT = {w: set(c.split()) for ws, c in {'of from without near around against during': 'gent', 'in on at': 'loct', 'into onto': 'accs', 'with by between': 'ablt', 'to': 'datv',
        'for through about': 'accs', 'after': 'gent', 'than': 'nomn'}.items() for w in ws.split()}


def fits_here(p, run):
    """Whether a model's phrase can stand in this spot. Says why not, or ''."""
    ws = p['words']
    inside = [w for w in ws if w['at'] >= p['at'] and w['end'] <= p['end']]
    if not inside: return 'words cut in half'
    if re.search(r'\b[зв] мн', p['uk'], re.I): return 'says з мною for зі мною'
    i = ws.index(inside[0])
    before = ws[i - 1] if i else None
    after = ws[i + len(inside)] if i + len(inside) < len(ws) else None
    if any(w['tag'] == 'Verb' for w in inside): return 'has a verb'
    if after and after['text'][0] in "'’": return "before an 's"
    pos = [{str(r.tag.POS) for r in readings(w)} for w in run]
    if any(x <= {'VERB', 'PRED', 'None'} for x in pos): return 'has a verb'
    if len(run) == 1 and 'ADVB' in pos[0]:
        # "восени" is "in autumn", so it can't stand for "the autumn".
        return 'an adverb for a thing' if inside[-1]['tag'] == 'Noun' and inside[0]['text'].lower() in ('the', 'my', 'your', 'his', 'her', 'its', 'our', 'their') else ''
    prep = run[0].lower() in AFTER
    first = inside[0]['text'].lower()
    if inside[0]['tag'] == 'Preposition':
        if first == 'for' and run[0].lower() == 'для' and inside[-1]['lemma'].lower() in ('year', 'month', 'week', 'day', 'hour', 'minute', 'second', 'century'): return 'the wrong "for"'
        if not prep and first not in ALONE: return ''  # "in the morning" is one word
    elif prep: return '' if inside[0]['tag'] == 'Adverb' else 'a preposition only one of them has'
    # Each half of "x and y" on its own, up to its noun; what follows the noun depends on the noun.
    halves, now, done = [], [], False
    for w, x in zip(run[prep:], pos[prep:]):
        if 'CONJ' in x and now: halves.append(now); now, done = [], False; continue
        if done: continue
        if 'NUMR' in x and 'ADJF' not in x or 'ADVB' in x and not x & {'NOUN', 'ADJF'}: return '' if inside[0]['tag'] in ('Preposition', 'Adverb', 'Number') else 'can\'t check it'
        now.append(w); done = 'NOUN' in x and not x & {'ADJF', 'NPRO'}
    halves.append(now)
    cases = None
    for h in halves:
        f = agree(([run[0]] if prep else []) + h) if h else None
        if not f: return 'endings disagree'
        mine = {x[0] for x in f}
        # "світлий день" and "день і ніч": one side can be the noun's own "of".
        cases = mine if cases is None else cases & mine
    if not cases: return 'endings disagree'
    if prep: return ''
    if inside[0]['tag'] == 'Preposition': return '' if cases & ALONE[first] else 'wrong form for the English'
    if before and before['tag'] == 'Preposition': want = LEFT.get(before['text'].lower(), set())
    elif before and before['tag'] == 'Verb': want = {'nomn'} if before['lemma'].lower() in BE else {'accs'}
    elif not before or before['tag'] in ('SentenceTerminator', 'OpenQuote') or after and after['tag'] == 'Verb': want = {'nomn'}
    else: want = {'nomn'} if cases >= {'nomn', 'accs'} else set()
    return '' if cases & want else 'wrong form for the English'


def haiku(line):
    p = json.loads(line)
    run = WORD.findall(p['uk'])
    ws = [explain(w) for w in run]
    # Not Ukrainian, or a word no dictionary knows: leave the English.
    if not ws or re.search(r'[a-zыэъё]', p['uk'], re.I) or not all(readings(w)[0].is_known for w in run): why['not Ukrainian'] += 1; return
    no = fits_here(p, run)
    why[no or 'kept'] += 1
    if no: return
    fits = agree(run)
    if fits: ws = [explain(w, None, {f[0] for f in fits}) for w in run]
    yield {'id': p['id'], 'at': p['at'], 'end': p['end'], 'uk': p['uk'], 'words': ws}


if __name__ == '__main__':
    if sys.argv[1] == 'list':
        some = [l for l, (r, pos) in RANK.items() if r <= 1200 and pos in SMALL]
        print(', '.join(sorted(LIKELY | POSSIBLE) + [l for l in some if l not in LIKELY | POSSIBLE]))
    else:
        for line in sys.stdin:
            for p in {'mac': mac, 'haiku': haiku}[sys.argv[1]](line):
                p['level'] = max(w['level'] for w in p['words'])
                print(json.dumps(p, ensure_ascii=False), flush=True)
        # The first time round: what to translate alone.
        if need: print(json.dumps({'need': need}, ensure_ascii=False))
        if why: print(dict(why.most_common()), file=sys.stderr)
