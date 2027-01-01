"""Converts the published PyTorch checkpoints of SCNet and Demucs into the graphs the stems crate loads.

Run by make-torch-model.sh, which makes the environment and fetches everything. Usage:
    python make_torch_model.py MODEL WORK_DIR OUT.onnx [SONG.wav REFERENCE_DIR]

MODEL is scnet, scnet-large or demucs. The networks are the projects' own code (MIT; SCNet Copyright
(c) 2024 starrytong, Demucs Copyright (c) Meta Platforms, Inc. and affiliates). Checkpoints are only
opened with `weights_only=True`. The Fourier transforms before and after a network are the crate's
work, so a graph starts and ends at the spectrum, its real and imaginary parts as channels (L.re,
L.im, R.re, R.im).

SCNet:  one file with its weights. In: [1, 4, 2049, T]. Out: [1, stems, 4, 2049, T].
Demucs: a graph without weights. Each weight is a range of bytes in the publisher's own file, which
        stores them uncompressed. In: mix [1, 2, L] and spectrum [1, 4, 2048, L / 1024]. Out: both
        branches, [1, stems, 4, 2048, L / 1024] and [1, stems, 2, L], which the crate adds up.

With a song (44.1 kHz, stereo) it also writes what the published code makes of it, for the crate's
`real_*_matches_the_published_code` tests: raw float32 files, the left channel and then the right.
"""

import hashlib
import math
import os
import sys
import types
import warnings
import zipfile
from fractions import Fraction
from unittest.mock import patch

import numpy as np
import onnx
import torch
from onnx import TensorProto, helper, numpy_helper
from torch.nn.functional import glu

RATE, HOP = 44100, 1024
# SCNet's frames per segment: 11.1 s, as long as the pieces it learned from. Even, as its network needs.
SCNET_FRAMES = 480

tensor_mean = torch.Tensor.mean


def mean(x, dim, keepdim=True):
    """The mean one axis at a time: adding up millions of float32 values in one go is off by 1e-3."""
    for axis in sorted([dim] if isinstance(dim, int) else dim, reverse=True):
        x = tensor_mean(x, axis, keepdim=True)
    return x


def std(x, dim, keepdim=True):
    count = math.prod(int(x.shape[axis]) for axis in dim)
    return torch.sqrt(mean((x - mean(x, dim)) ** 2, dim) * (count / (count - 1)))


def group_norm(self, x):
    assert self.num_groups == 1
    dim = tuple(range(1, x.dim()))
    centred = x - mean(x, dim)
    shape = [-1] + [1] * (x.dim() - 2)
    return centred / torch.sqrt(mean(centred**2, dim) + self.eps) * self.weight.view(shape) + self.bias.view(shape)


def export(net, arguments, names, outputs, out):
    # A segment has one length, so every shape goes into the graph as plain numbers.
    traced = torch._C.TensorBase.shape
    shape = property(lambda x: torch.Size(int(size) for size in traced.__get__(x)))
    warnings.filterwarnings("ignore", category=torch.jit.TracerWarning)
    with patch.multiple(torch.Tensor, mean=mean, std=std, shape=shape, create=True), patch.object(torch.nn.GroupNorm, "forward", group_norm):
        torch.onnx.export(net, arguments, out, opset_version=17, input_names=names, output_names=outputs, dynamo=False)
    model = onnx.load(out)
    onnx.checker.check_model(model)
    del model.graph.value_info[:]
    return model


def shorten(graph):
    """Short names: the exporter's are most of the size of a graph without weights."""
    outside, short = {value.name for value in [*graph.input, *graph.output]}, {}
    for node in graph.node:
        node.ClearField("name")
        for names in (node.input, node.output):
            for i, name in enumerate(names):
                if name and name not in outside:
                    names[i] = short.setdefault(name, f"v{len(short)}")
    for weight in graph.initializer:
        weight.name = short[weight.name]


def write(model, out, metadata):
    for key, value in metadata.items():
        model.metadata_props.add(key=key, value=value)
    with open(out, "wb") as file:
        file.write(model.SerializeToString())
    print(f"written {out}: {model.ByteSize()} bytes, {len(model.graph.node)} nodes")


class Path(torch.nn.Module):
    """Group norm, bidirectional LSTM over the first axis of [steps, batch, channels], linear layer.
    The norm's gain and offset become part of the LSTM's weights."""

    def __init__(self, norm, lstm, linear):
        super().__init__()
        self.eps, self.lstm, self.linear = norm.eps, lstm, linear
        lstm.batch_first = False
        for end in ("", "_reverse"):
            weight, bias = getattr(lstm, "weight_ih_l0" + end), getattr(lstm, "bias_ih_l0" + end)
            bias.data = (bias.double() + weight.double() @ norm.bias.double()).float()
            weight.data = weight * norm.weight

    def forward(self, x):
        dim = (0, 1, 2)
        centred = x - mean(x, dim)
        return x + self.linear(self.lstm(centred * (1 / torch.sqrt(mean(centred**2, dim) + self.eps)))[0])


class DualPath(torch.nn.Module):
    """SCNet's DualPathRNN for a batch of one: along the frequencies, then along the time."""

    def __init__(self, of):
        super().__init__()
        self.paths = torch.nn.ModuleList(Path(*parts) for parts in zip(of.norm_layers, of.lstm_layers, of.linear_layers))

    def forward(self, x):
        x = self.paths[0](x[0].permute(1, 2, 0))
        x = self.paths[1](x.permute(1, 0, 2))
        return x.permute(2, 1, 0)[None]


class Fourier(torch.nn.Module):
    """SCNet's FeatureConversion, a real FFT over the frames and its inverse, as a matrix product."""

    def __init__(self, of, frames):
        super().__init__()
        self.inverse, self.half = of.inverse, of.channels // 2
        k, t = np.arange(frames // 2 + 1)[None, :], np.arange(frames)[:, None]
        angle = 2 * np.pi * (k * t % frames) / frames
        table = np.stack([np.cos(angle), -np.sin(angle)]) / math.sqrt(frames)
        if self.inverse:
            table = (table * np.where((k == 0) | (k == frames // 2), 1, 2)).transpose(0, 2, 1)
        self.table = torch.nn.Parameter(torch.tensor(table, dtype=torch.float32))

    def forward(self, x):
        cos, sin = self.table
        if self.inverse:
            return x[:, : self.half] @ cos + x[:, self.half :] @ sin
        return torch.cat([x @ cos, x @ sin], dim=1)


class Fusion(torch.nn.Module):
    """SCNet's FusionLayer. It feeds the same channels in twice, so the kernel's halves add up."""

    def __init__(self, of):
        super().__init__()
        self.conv, half = of.conv, of.conv.in_channels // 2
        self.conv.weight = torch.nn.Parameter(self.conv.weight[:, :half] + self.conv.weight[:, half:])
        self.conv.in_channels = half

    def forward(self, x, skip):
        return glu(self.conv(x + skip), dim=1)


class ScnetSpectrum(torch.nn.Module):
    """`SCNet.forward` between its two Fourier transforms."""

    def __init__(self, net):
        super().__init__()
        self.net = net

    def forward(self, x):
        net, (batch, _, bins, frames) = self.net, x.shape
        offset, scale = mean(x, (1, 2, 3)), std(x, (1, 2, 3))
        x = (x - offset) / (1e-5 + scale)
        saved = []
        for layer in net.encoder:
            x, *skip = layer(x)
            saved.append(skip)
        x = net.separation_net(x)
        for fusion, up in net.decoder:
            skip, *lengths = saved.pop()
            x = up(fusion(x, skip), *lengths)
        return x.view(batch, len(net.sources), -1, bins, frames) * scale[:, None] + offset[:, None]


def load_scnet(model, work):
    import yaml
    from scnet.SCNet import SCNet

    config = "source/scnet/conf/config.yaml" if model == "scnet" else f"download/{model}.yaml"
    with open(f"{work}/{config}") as file:
        net = SCNet(**yaml.safe_load(file)["model"])
    state = torch.load(f"{work}/download/{model}.th", map_location="cpu", weights_only=True)["best_state"]
    net.load_state_dict({name.removeprefix("module."): value for name, value in state.items()})
    return net.eval()


def scnet(net, out):
    middle = net.separation_net
    for i in range(len(middle.dp_modules)):
        middle.dp_modules[i] = DualPath(middle.dp_modules[i])
        middle.feature_conversion[i] = Fourier(middle.feature_conversion[i], SCNET_FRAMES)
    for layer in net.decoder:
        layer[0] = Fusion(layer[0])
    model = export(ScnetSpectrum(net), (torch.zeros(1, 4, 2049, SCNET_FRAMES),), ["spectrum"], ["stems"], out)
    graph = model.graph
    for node in graph.node:
        if node.op_type == "LSTM":  # its state starts at zero, which is the default
            del node.input[4:], node.output[1:]
    while True:  # whatever only fed that state goes too
        used = {name for node in graph.node for name in node.input} | {output.name for output in graph.output}
        unused = [node for node in graph.node if used.isdisjoint(node.output)]
        if not unused:
            break
        for node in unused:
            graph.node.remove(node)
    for weight in [weight for weight in graph.initializer if weight.name not in used]:
        graph.initializer.remove(weight)
    onnx.checker.check_model(model)
    write(model, out, {"source": "SCNet (starrytong/SCNet, MIT)", "stems": ",".join(net.sources)})


def load_demucs(checkpoint):
    from demucs.htdemucs import HTDemucs

    torch.serialization.add_safe_globals([HTDemucs, Fraction, np.core.multiarray.scalar, np.dtype, type(np.dtype("float64"))])
    package = torch.load(checkpoint, map_location="cpu", weights_only=True)
    net = HTDemucs(*package["args"], **package["kwargs"])
    net.load_state_dict(package["state"])
    return net.eval(), package["state"]


def stored_ranges(checkpoint):
    """Where the checkpoint, an uncompressed ZIP file, keeps each block of numbers: SHA-256 -> (offset, length)."""
    ranges = {}
    with zipfile.ZipFile(checkpoint) as archive, open(checkpoint, "rb") as file:
        for entry in archive.infolist():
            assert entry.compress_type == zipfile.ZIP_STORED
            file.seek(entry.header_offset + 26)
            name, extra = np.frombuffer(file.read(4), "<u2")
            offset = entry.header_offset + 30 + int(name) + int(extra)
            file.seek(offset)
            ranges[hashlib.sha256(file.read(entry.file_size)).digest()] = (offset, entry.file_size)
    return ranges


class DemucsBranches(torch.nn.Module):
    """`HTDemucs.forward` between its two Fourier transforms, with its weights as inputs: so the
    exporter leaves them as they are in the publisher's file."""

    def __init__(self, net, names):
        super().__init__()
        self.net, self.places = net, []
        for name in names:
            module, _, leaf = name.rpartition(".")
            self.places.append((net.get_submodule(module), leaf))
            del self.places[-1][0]._parameters[leaf]

    def forward(self, mix, spectrum, *weights):
        from demucs import transformer

        net, branch = self.net, []
        *weights, steps, rates, periods = weights

        def waves(count):
            angle = steps[:count] * rates
            return torch.stack([torch.sin(angle), torch.cos(angle)], dim=-1).flatten(1).T

        def table_2d(width, height, frames, *_):  # the same numbers as create_2d_sin_embedding
            grid = (1, width // 2, height, frames)
            return torch.cat([waves(frames)[None, :, None].expand(grid), waves(height)[None, :, :, None].expand(grid)], dim=1)

        transformer.create_2d_sin_embedding = table_2d
        net.crosstransformer._get_pos_embedding = lambda *_: torch.cat([torch.cos(steps / periods), torch.sin(steps / periods)], dim=-1)[:, None]
        net._spec = lambda _: spectrum
        net._magnitude = lambda z: z
        net._mask = lambda _, m: m
        net._ispec = lambda z, _: branch.append(z) or 0
        for (module, leaf), weight in zip(self.places, weights):
            setattr(module, leaf, weight)
        time = net(mix)
        return branch[0], time


def demucs(net, state, checkpoint, out):
    length = int(net.segment * RATE)
    frames, bins = math.ceil(length / HOP), net.nfft // 2
    # The transformer's tables of positions take 8 MB; what they are calculated from takes 7 kB.
    half, period = net.bottom_channels // 2, net.crosstransformer.max_period
    positions = {
        "steps": torch.arange(math.ceil(length / 4**net.depth), dtype=torch.float32)[:, None],
        "rates": torch.exp(torch.arange(0.0, half, 2) * -(math.log(period) / half)),
        "periods": period ** (torch.arange(half) / (half - 1)),
    }
    torch.backends.mha.set_fastpath_enabled(False)
    names = [*state, *positions]
    inputs = (torch.zeros(1, net.audio_channels, length), torch.zeros(1, 2 * net.audio_channels, bins, frames))
    weights = [value.float() for value in state.values()] + list(positions.values())
    model = export(DemucsBranches(net, state), (*inputs, *weights), ["mix", "spectrum", *names], ["spectra", "waves"], out)

    graph, file, ranges = model.graph, os.path.basename(checkpoint), stored_ranges(checkpoint)
    used = {name for node in graph.node for name in node.input}
    assert used.issuperset(names), sorted(set(names) - used)
    for value in [value for value in graph.input if value.name in names]:
        graph.input.remove(value)
    casts = []
    for name, value in state.items():
        assert value.dtype == torch.float16
        offset, size = ranges[hashlib.sha256(value.contiguous().numpy().tobytes()).digest()]
        weight = graph.initializer.add(name=f"{name}/stored", data_type=TensorProto.FLOAT16, dims=value.shape, data_location=TensorProto.EXTERNAL)
        for item in [("location", file), ("offset", str(offset)), ("length", str(size))]:
            weight.external_data.add(key=item[0], value=item[1])
        casts.append(helper.make_node("Cast", [weight.name], [name], name=f"{name}/cast", to=TensorProto.FLOAT))
    graph.initializer.extend(numpy_helper.from_array(value.numpy(), name) for name, value in positions.items())
    nodes = [*casts, *graph.node]
    del graph.node[:]
    graph.node.extend(nodes)
    shorten(graph)
    with open(checkpoint, "rb") as weights_file:
        digest = hashlib.file_digest(weights_file, "sha256").hexdigest()
    metadata = {
        "source": "HTDemucs (facebookresearch/demucs, MIT), without its weights",
        "stems": ",".join(net.sources),
        "weights_file": file,
        "weights_size": str(os.path.getsize(checkpoint)),
        "weights_sha256": digest,
    }
    write(model, out, metadata)


def reference(net, song, folder):
    """The song the published way (`demucs/separate.py`; SCNet's inference is the same), without the random shift."""
    import soundfile
    from demucs.apply import apply_model

    audio, rate = soundfile.read(song, dtype="float32", always_2d=True)
    assert rate == RATE and audio.shape[1] == 2, "the song has to be 44.1 kHz stereo"
    mix = torch.from_numpy(audio.T)
    mono = mix.mean(0)
    stems = apply_model(net, ((mix - mono.mean()) / mono.std())[None], shifts=0, overlap=0.25)[0] * mono.std() + mono.mean()
    os.makedirs(folder, exist_ok=True)
    for name, samples in [("mix", mix), *zip(net.sources, stems)]:
        samples.numpy().astype("<f4").tofile(f"{folder}/{name}.f32")
    print(f"written {folder}: what the published code makes of {len(audio) / RATE:.0f} s")


def main(model, work, out, song=None, folder=None):
    for name, value in [("omegaconf", "OmegaConf"), ("dora", "log"), ("dora.log", "fatal")]:
        module = sys.modules[name] = types.ModuleType(name)  # only Demucs' training code needs these packages
        setattr(module, value, None)
    sys.path[:0] = [f"{work}/source/scnet", f"{work}/source/demucs"]
    if model == "demucs":
        checkpoint = f"{work}/download/955717e8-8726e21a.th"
        net, state = load_demucs(checkpoint)
        if song:
            reference(net, song, folder)
        demucs(net, state, checkpoint, out)
    else:
        net = load_scnet(model, work)
        if song:
            length = (SCNET_FRAMES - 2) * HOP  # its own padding adds one hop, so this gives SCNET_FRAMES
            net.samplerate, net.segment, net.valid_length = RATE, Fraction(length, RATE), lambda _: length
            reference(net, song, folder)
        scnet(net, out)


if __name__ == "__main__":
    if len(sys.argv) not in (4, 6) or sys.argv[1] not in ("scnet", "scnet-large", "demucs"):
        sys.exit(__doc__)
    with torch.no_grad():
        main(*sys.argv[1:])
