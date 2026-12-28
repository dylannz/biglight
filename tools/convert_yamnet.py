"""Turn Google's YAMNet weights into the plain file biglight reads.

    python -I tools/convert_yamnet.py yamnet.h5 yamnet_class_map.csv ears.net

Both come from the TensorFlow authors, under the Apache 2.0 licence:
https://github.com/tensorflow/models/tree/master/research/audioset/yamnet
Needs only numpy. Each layer's evening out is folded into its weights, and of
what it can name only the voices are kept.
"""

import csv
import json
import struct
import sys

import numpy as np

VOICES = [
    'Speech', 'Singing', 'Choir', 'Chant', 'Child singing', 'Synthetic singing',
    'Rapping', 'Vocal music', 'A capella',
]


def read_h5(path):
    """Every array in a file as Keras writes them, by name."""
    b = open(path, 'rb').read()
    at = lambda f, o: struct.unpack_from('<' + f, b, o)
    out = {}

    def messages(o):
        _, _, n, _, size = at('BBHII', o)
        blocks = [(o + 16, size)]
        while blocks and n > 0:
            p, long = blocks.pop(0)
            end = p + long
            while p + 8 <= end and n > 0:
                kind, size = at('HH', p)
                p += 8
                n -= 1
                if kind == 0x10:
                    blocks.append(at('QQ', p))
                else:
                    yield kind, p
                p += size

    def children(node, names):
        if b[node:node + 4] == b'TREE':
            for i in range(at('H', node + 6)[0]):
                yield from children(at('Q', node + 32 + 16 * i)[0], names)
            return
        start = at('Q', names + 24)[0]
        for i in range(at('H', node + 6)[0]):
            name, head = at('QQ', node + 8 + 40 * i)
            name += start
            yield b[name:b.index(b'\0', name)].decode(), head

    def walk(o, path):
        m = dict(messages(o))
        if 0x11 in m:
            for name, head in children(*at('QQ', m[0x11])):
                walk(head, path + '/' + name)
        elif 8 in m:
            shape = at('%dQ' % b[m[1] + 1], m[1] + (8 if b[m[1]] == 1 else 4))
            assert b[m[8]] == 3 and b[m[8] + 1] == 1, path
            out[path] = np.frombuffer(b, '<f4', int(np.prod(shape)), at('Q', m[8] + 2)[0]).reshape(shape)

    walk(at('Q', 64)[0], '')
    return out


def main(weights, names, to):
    w = read_h5(weights)

    def get(end):
        (name,) = [k for k in w if k.endswith(end)]
        return w[name]

    def even(layer, kernel):
        """`kernel` has its outputs last."""
        by = 1 / np.sqrt(get(layer + '/bn/moving_variance:0') + 1e-4)
        return kernel * by, get(layer + '/bn/beta:0') - get(layer + '/bn/moving_mean:0') * by

    out = {}
    out['first'], out['first.plus'] = even('layer1/conv', get('layer1/conv/kernel:0').reshape(9, 32))
    for i in range(2, 15):
        k = get(f'layer{i}/depthwise_conv/depthwise_kernel:0')
        out[f'{i}.each'], out[f'{i}.each.plus'] = even(f'layer{i}/depthwise_conv', k.reshape(9, -1))
        k = get(f'layer{i}/pointwise_conv/kernel:0')
        out[f'{i}.mix'], out[f'{i}.mix.plus'] = even(f'layer{i}/pointwise_conv', k[0, 0])
    listed = [r[2] for r in csv.reader(open(names))][1:]
    keep = [listed.index(v) for v in VOICES if v in listed]
    (kernel,) = [v for v in w.values() if v.shape == (1024, 521)]
    (plus,) = [v for v in w.values() if v.shape == (521,)]
    out['voices'], out['voices.plus'] = kernel[:, keep], plus[keep]
    with open(to, 'wb') as f:
        f.write(json.dumps({k: list(v.shape) for k, v in out.items()}).encode() + b'\n')
        for v in out.values():
            f.write(v.astype('<f4').tobytes())


main(*sys.argv[1:])
