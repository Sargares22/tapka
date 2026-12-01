"""Compares the pictures the stand draws of the record's scenes with the record's own (tests/golden/shots,
taken in Chrome of the web page the capsule once was), square by square of 16 by 16 dots, and puts each pair side by side with the squares that differ.

Run: python scripts/shots-diff.py <folder of pictures, named as in tests/golden/shots> [folder for pairs]

A square differs by the mean difference of its dots, 0..255 a channel with the colour times its alpha.
TEXT is for squares a text of the scene touches: two engines of text differ there by up to 14.6 (the
letters moved by a quarter of a px, or a little heavier). REST is for all others: there the same picture
drawn another way differs by 3.9, a shadow left out by 6 and more. A small error of a colour, 6 of 255,
is under both: the colours are held by tests/golden.rs, not here. A built-in icon with a dashed line goes
as a text: two engines start the dashes after a corner up to a dot apart (9.6)."""
import glob
import json
import os
import sys

from PIL import Image, ImageChops, ImageDraw

TEXT, REST = 16.0, 5.0
SIDE, SCALE = 16, 2
root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')


def squares(a, b):
    total = None
    for x, y in zip(a.split(), b.split()):
        w, h = x.size
        full = Image.new('L', (w + -w % SIDE, h + -h % SIDE))
        full.paste(ImageChops.difference(x, y), (0, 0))
        small = full.convert('F').resize((full.size[0] // SIDE, full.size[1] // SIDE), Image.BOX)
        row = list(small.getdata())
        total = row if total is None else [p + q for p, q in zip(total, row)]
        columns = small.size[0]
    return columns, [t / 4 for t in total]


def dashed():
    """The built-in icons with a dashed line, by the hash the record has for an icon."""
    found = set()
    for path in glob.glob(os.path.join(root, 'glyphs', '*.svg')):
        with open(path, encoding='utf8', newline='') as f:
            svg = f.read().replace('\r', '')
        if 'stroke-dasharray' in svg:
            h = 0x811c9dc5
            for b in svg.encode('utf8'):
                h = (h ^ b) * 0x01000193 & 0xffffffff
            found.add(f'{h:08x}')
    return found


def main():
    drawn, loose = sys.argv[1], dashed()
    pairs = sys.argv[2] if len(sys.argv) > 2 else os.path.join(root, 'target', 'pairs')
    os.makedirs(pairs, exist_ok=True)
    with open(os.path.join(root, 'tests', 'golden', 'scenes.jsonl'), encoding='utf8') as f:
        scenes = [json.loads(line) for line in f]
    bad = 0
    for scene in scenes:
        name = scene['name'].split('/')[1] + '.png'
        want = Image.open(os.path.join(root, 'tests', 'golden', 'shots', name)).convert('RGBA')
        path = os.path.join(drawn, name)
        if not os.path.exists(path):
            print(f'{name}: not drawn')
            bad += 1
            continue
        got = Image.open(path).convert('RGBA')
        if got.size != want.size:
            print(f'{name}: {got.size}, the page {want.size}')
            bad += 1
            continue
        columns, found = squares(want.convert('RGBa'), got.convert('RGBa'))
        texts = [[v * SCALE for v in op['r']] for op in scene['ops'] if op['k'] == 'text' or op.get('h') in loose]
        over, worst = [], {TEXT: 0.0, REST: 0.0}
        for i, differs in enumerate(found):
            x, y = i % columns * SIDE, i // columns * SIDE
            in_text = any(x < l + w and l < x + SIDE and y < t + h and t < y + SIDE for l, t, w, h in texts)
            limit = TEXT if in_text else REST
            worst[limit] = max(worst[limit], differs)
            if differs > limit:
                over.append((x, y))
        sheet = Image.new('RGBA', (want.size[0] * 2 + 20, want.size[1]), (128, 128, 128, 255))
        sheet.alpha_composite(want, (0, 0))
        sheet.alpha_composite(got, (want.size[0] + 20, 0))
        pen = ImageDraw.Draw(sheet)
        for x, y in over:
            pen.rectangle((x + want.size[0] + 20, y, x + want.size[0] + 20 + SIDE, y + SIDE), outline=(255, 0, 0, 255))
        sheet.save(os.path.join(pairs, name))
        print(f'{name}: text {worst[TEXT]:.1f} of {TEXT:g}, the rest {worst[REST]:.1f} of {REST:g}' + (f', {len(over)} squares over' if over else ''))
        bad += bool(over)
    print(f'{len(scenes) - bad} of {len(scenes)} pictures as the page; pairs in {pairs}')
    sys.exit(1 if bad else 0)


main()
