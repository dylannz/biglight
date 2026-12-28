"""Turn the official Beat This! checkpoint into the file biglight reads.

Beat This! is by CPJKU (https://github.com/CPJKU/beat_this), MIT licence.
Needs PyTorch. python convert_beat_this.py small0.ckpt beat.net
"""

import json
import sys

import torch

ckpt = torch.load(sys.argv[1], map_location="cpu", weights_only=True)
state = {k.replace("model.", "", 1).replace("_orig_mod.", ""): v for k, v in ckpt["state_dict"].items()}
hyper = ckpt["hyper_parameters"]
assert (hyper["spect_dim"], hyper["head_dim"], hyper["stem_dim"], hyper["fps"]) == (128, 32, 32, 50)
out = {}
for name, v in state.items():
    if name.endswith("running_mean"):
        # A batch norm, once trained, is only a scale and a shift.
        at = name[: -len("running_mean")]
        scale = state[at + "weight"] / torch.sqrt(state[at + "running_var"] + 1e-5)
        out[at + "scale"] = scale
        out[at + "shift"] = state[at + "bias"] - v * scale
        continue
    norm = name.rsplit(".", 1)[0] + ".running_var" in state
    if norm or "rotary_embed" in name and name != "transformer_blocks.layers.0.0.rotary_embed.freqs":
        continue
    out["freqs" if "rotary_embed" in name else name] = v
head = {k: list(v.shape) for k, v in out.items()}
with open(sys.argv[2], "wb") as f:
    f.write(json.dumps(head).encode() + b"\n")
    for v in out.values():
        f.write(v.float().contiguous().numpy().astype("<f4").tobytes())
print(len(out), "tensors", hyper["transformer_dim"], "wide", hyper["n_layers"], "deep")
