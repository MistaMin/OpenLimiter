"""Converts Spleeter's published 4-stem checkpoint into the ONNX graph the stems crate loads.

Run by make-model.sh, which makes the environment and fetches the checkpoint. Usage:
    python make_model.py CHECKPOINT_DIR OUT.onnx PROBE_DIR

The network is Spleeter's own 4-stem U-Net (`spleeter/model/functions/unet.py`, version 2.4.0, MIT
licence, Copyright (c) 2019-present, Deezer SA), its layers made in the same order so that the
checkpoint's variable names match, with the parameters of `spleeter/resources/4stems.json`. The
graph takes the mix's STFT magnitudes [1, T, F, 2] (T = 512 frames, F = 1024 bins, channels last)
and gives each instrument's estimated magnitudes, same shape, as the outputs "vocals", "drums",
"bass", "other" (the instrument list's order). Full precision (float32). Ratio masks are made by
the crate from these, as Spleeter does.

Checks before writing: every variable of the graph is restored from the checkpoint and every
model variable of the checkpoint is used; the ONNX graph, run by onnxruntime, gives what
TensorFlow gives from the checkpoint on a probe input. The probe and onnxruntime's outputs are
written to PROBE_DIR for the crate's `real_model_matches_reference_runtime` test.
"""

import heapq
import os
import sys
from functools import partial

import numpy as np

os.environ.setdefault("TF_CPP_MIN_LOG_LEVEL", "2")
import tensorflow as tf  # noqa: E402
from tensorflow.compat.v1.keras.initializers import he_uniform  # noqa: E402
from tensorflow.keras.layers import ELU, BatchNormalization, Concatenate, Conv2D, Conv2DTranspose, Dropout, Multiply  # noqa: E402

INSTRUMENTS = ["vocals", "drums", "bass", "other"]
T, F = 512, 1024
FILTERS = [16, 32, 64, 128, 256, 512]
# Checkpoint entries that are not model weights (the optimiser's state, the step).
NOT_WEIGHTS = ("Adam", "beta1_power", "beta2_power", "global_step")


def apply_unet(input_tensor, output_name):
    """Spleeter's `apply_unet` for the 4-stem parameters (ELU in both halves, mask by sigmoid)."""
    conv_activation_layer = ELU()
    deconv_activation_layer = ELU()
    kernel_initializer = he_uniform(seed=50)
    conv2d_factory = partial(Conv2D, strides=(2, 2), padding="same", kernel_initializer=kernel_initializer)
    conv1 = conv2d_factory(FILTERS[0], (5, 5))(input_tensor)
    batch1 = BatchNormalization(axis=-1)(conv1)
    rel1 = conv_activation_layer(batch1)
    conv2 = conv2d_factory(FILTERS[1], (5, 5))(rel1)
    batch2 = BatchNormalization(axis=-1)(conv2)
    rel2 = conv_activation_layer(batch2)
    conv3 = conv2d_factory(FILTERS[2], (5, 5))(rel2)
    batch3 = BatchNormalization(axis=-1)(conv3)
    rel3 = conv_activation_layer(batch3)
    conv4 = conv2d_factory(FILTERS[3], (5, 5))(rel3)
    batch4 = BatchNormalization(axis=-1)(conv4)
    rel4 = conv_activation_layer(batch4)
    conv5 = conv2d_factory(FILTERS[4], (5, 5))(rel4)
    batch5 = BatchNormalization(axis=-1)(conv5)
    rel5 = conv_activation_layer(batch5)
    conv6 = conv2d_factory(FILTERS[5], (5, 5))(rel5)
    batch6 = BatchNormalization(axis=-1)(conv6)
    _ = conv_activation_layer(batch6)
    conv2d_transpose_factory = partial(Conv2DTranspose, strides=(2, 2), padding="same", kernel_initializer=kernel_initializer)
    up1 = conv2d_transpose_factory(FILTERS[4], (5, 5))(conv6)
    up1 = deconv_activation_layer(up1)
    batch7 = BatchNormalization(axis=-1)(up1)
    drop1 = Dropout(0.5)(batch7)
    merge1 = Concatenate(axis=-1)([conv5, drop1])
    up2 = conv2d_transpose_factory(FILTERS[3], (5, 5))(merge1)
    up2 = deconv_activation_layer(up2)
    batch8 = BatchNormalization(axis=-1)(up2)
    drop2 = Dropout(0.5)(batch8)
    merge2 = Concatenate(axis=-1)([conv4, drop2])
    up3 = conv2d_transpose_factory(FILTERS[2], (5, 5))(merge2)
    up3 = deconv_activation_layer(up3)
    batch9 = BatchNormalization(axis=-1)(up3)
    drop3 = Dropout(0.5)(batch9)
    merge3 = Concatenate(axis=-1)([conv3, drop3])
    up4 = conv2d_transpose_factory(FILTERS[1], (5, 5))(merge3)
    up4 = deconv_activation_layer(up4)
    batch10 = BatchNormalization(axis=-1)(up4)
    merge4 = Concatenate(axis=-1)([conv2, batch10])
    up5 = conv2d_transpose_factory(FILTERS[0], (5, 5))(merge4)
    up5 = deconv_activation_layer(up5)
    batch11 = BatchNormalization(axis=-1)(up5)
    merge5 = Concatenate(axis=-1)([conv1, batch11])
    up6 = conv2d_transpose_factory(1, (5, 5), strides=(2, 2))(merge5)
    up6 = deconv_activation_layer(up6)
    batch12 = BatchNormalization(axis=-1)(up6)
    up7 = Conv2D(2, (4, 4), dilation_rate=(2, 2), activation="sigmoid", padding="same", kernel_initializer=kernel_initializer)(batch12)
    return Multiply(name=output_name)([up7, input_tensor])


def canonical(model):
    """The converted graph in one form, whatever order the converter took: the nodes in
    topological order, ties by name; the weights named by their first use. The converter orders
    independent branches and keeps one name of merged equal weights as its run happens to go, so
    without this the same checkpoint gives other bytes each run."""
    graph = model.graph
    nodes = list(graph.node)
    made_by = {out: i for i, node in enumerate(nodes) for out in node.output}
    needs = [{made_by[name] for name in node.input if name in made_by} for node in nodes]
    users = [[] for _ in nodes]
    for i, sources in enumerate(needs):
        for source in sources:
            users[source].append(i)
    waiting = [len(sources) for sources in needs]
    ready = [(nodes[i].name, i) for i in range(len(nodes)) if waiting[i] == 0]
    heapq.heapify(ready)
    order = []
    while ready:
        _, i = heapq.heappop(ready)
        order.append(i)
        for user in users[i]:
            waiting[user] -= 1
            if waiting[user] == 0:
                heapq.heappush(ready, (nodes[user].name, user))
    assert len(order) == len(nodes), "the graph has a cycle"
    raw = [nodes[i].SerializeToString() for i in order]
    del graph.node[:]
    for item in raw:
        graph.node.add().ParseFromString(item)
    weights = {tensor.name for tensor in graph.initializer}
    new = {}
    for node in graph.node:
        for k, name in enumerate(node.input):
            if name in weights:
                node.input[k] = new.setdefault(name, f"w{len(new)}")
    tensors = sorted(graph.initializer, key=lambda tensor: int(new[tensor.name][1:]) if tensor.name in new else len(new))
    for tensor in tensors:
        tensor.name = new.get(tensor.name, tensor.name)
    raw = [tensor.SerializeToString() for tensor in tensors]
    del graph.initializer[:]
    for item in raw:
        graph.initializer.add().ParseFromString(item)



def main(checkpoint_dir, out_path, probe_dir):
    import onnxruntime
    import tf2onnx

    tf.compat.v1.disable_eager_execution()
    tf.compat.v1.keras.backend.set_learning_phase(0)  # inference: batch statistics as trained, no dropout
    graph = tf.Graph()
    with graph.as_default():
        mix = tf.compat.v1.placeholder(tf.float32, [1, T, F, 2], name="mix")
        outputs = [tf.identity(apply_unet(mix, f"{name}_spectrogram"), name=name) for name in INSTRUMENTS]
        variables = tf.compat.v1.global_variables()
        checkpoint = tf.train.latest_checkpoint(checkpoint_dir)
        if checkpoint is None:
            sys.exit(f"no checkpoint in {checkpoint_dir}")
        stored = dict(tf.train.list_variables(checkpoint))
        weights = {name for name in stored if not any(part in name for part in NOT_WEIGHTS)}
        names = {v.op.name for v in variables}
        if names != weights:
            sys.exit(f"the graph and the checkpoint differ: only in the graph {sorted(names - weights)[:5]}, only in the checkpoint {sorted(weights - names)[:5]}")
        for v in variables:
            if list(stored[v.op.name]) != v.shape.as_list():
                sys.exit(f"{v.op.name}: shape {v.shape.as_list()} in the graph, {stored[v.op.name]} in the checkpoint")
        count = sum(int(np.prod(stored[name])) for name in weights)
        print(f"checkpoint: {len(weights)} weight tensors, {count} numbers, all used")
        with tf.compat.v1.Session(graph=graph) as session:
            tf.compat.v1.train.Saver(variables).restore(session, checkpoint)
            rng = np.random.default_rng(1)
            # Magnitudes as the crate feeds them: non-negative, mostly small, some loud bins.
            probe = (np.abs(rng.standard_normal((1, T, F, 2))) * rng.exponential(0.5, (1, T, F, 2))).astype(np.float32)
            reference = session.run(outputs, {mix: probe})
            frozen = tf.compat.v1.graph_util.convert_variables_to_constants(session, graph.as_graph_def(), INSTRUMENTS)
    model, _ = tf2onnx.convert.from_graph_def(frozen, input_names=["mix:0"], output_names=[f"{name}:0" for name in INSTRUMENTS], opset=13)
    canonical(model)
    for item in [("source", "Spleeter 4stems v1.4.0 (deezer/spleeter, MIT)"), ("stems", ",".join(INSTRUMENTS))]:
        entry = model.metadata_props.add()
        entry.key, entry.value = item
    data = model.SerializeToString()
    session = onnxruntime.InferenceSession(data, providers=["CPUExecutionProvider"])
    got = session.run(None, {session.get_inputs()[0].name: probe})
    print("inputs:", [(i.name, i.shape) for i in session.get_inputs()])
    print("outputs:", [(o.name, o.shape) for o in session.get_outputs()])
    for name, want, have in zip(INSTRUMENTS, reference, got):
        worst = float(np.max(np.abs(want - have)))
        scale = float(np.max(np.abs(want)))
        print(f"{name}: onnxruntime against TensorFlow, worst {worst:.3g} of {scale:.3g}")
        if worst > 1e-4 * max(scale, 1.0):
            sys.exit(f"{name}: the converted graph does not give what the checkpoint gives")
    with open(out_path, "wb") as file:
        file.write(data)
    os.makedirs(probe_dir, exist_ok=True)
    probe.tofile(os.path.join(probe_dir, "probe_in.f32"))
    for i, out in enumerate(got):
        out.astype(np.float32).tofile(os.path.join(probe_dir, f"probe_out{i}.f32"))
    print(f"written {out_path}: {len(data)} bytes")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
