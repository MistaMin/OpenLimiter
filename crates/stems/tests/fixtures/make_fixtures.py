"""Generate synthetic HTDemucs-signature ONNX fixtures without model weights."""

import hashlib
from pathlib import Path
import struct

import onnx
from onnx import TensorProto as TP, helper

LENGTH = 8193
BINS = 2048
FRAMES = (LENGTH + 1023) // 1024
DIR = Path(__file__).parent
SCALES = [0.2, 0.3, 0.1, 0.4]
WEIGHT_NAME = "toy_demucs.weights"
WEIGHT_OFFSET = 8
WEIGHT_BYTES = struct.pack("<4f", *SCALES)
WEIGHT_FILE = b"fixture\x00" + WEIGHT_BYTES


def make_model(external=False, weight_name=WEIGHT_NAME):
    time_scale = helper.make_tensor("time_scale", TP.FLOAT, [1, 4, 1, 1], SCALES)
    if external:
        time_scale.ClearField("float_data")
        time_scale.data_location = TP.EXTERNAL
        for key, value in [
            ("location", weight_name),
            ("offset", str(WEIGHT_OFFSET)),
            ("length", str(len(WEIGHT_BYTES))),
        ]:
            time_scale.external_data.add(key=key, value=value)
    graph = helper.make_graph(
        [
            helper.make_node("Unsqueeze", ["mix", "axis"], ["stereo"]),
            helper.make_node("Mul", ["stereo", "time_scale"], ["time_out"]),
            helper.make_node("Unsqueeze", ["spec", "axis"], ["bins"]),
            helper.make_node("Mul", ["bins", "spec_scale"], ["spec_out"]),
        ],
        "toy_waveform_separator",
        [
            helper.make_tensor_value_info("mix", TP.FLOAT, [1, 2, LENGTH]),
            helper.make_tensor_value_info("spec", TP.FLOAT, [1, 4, BINS, FRAMES]),
        ],
        [
            helper.make_tensor_value_info("spec_out", TP.FLOAT, [1, 4, 4, BINS, FRAMES]),
            helper.make_tensor_value_info("time_out", TP.FLOAT, [1, 4, 2, LENGTH]),
        ],
        [
            helper.make_tensor("axis", TP.INT64, [1], [1]),
            helper.make_tensor("spec_scale", TP.FLOAT, [1, 4, 1, 1, 1], [0.01] * 4),
            time_scale,
        ],
    )
    return helper.make_model(graph, opset_imports=[helper.make_opsetid("", 17)])


def write_fixture(filename, check=None, weight_name=WEIGHT_NAME):
    model = make_model(external=check is not None, weight_name=weight_name)
    props = {"stems": "drums,bass,other,vocals"}
    if check:
        digest = hashlib.sha256(WEIGHT_FILE).hexdigest()
        props.update(weights_file=weight_name, weights_size=str(len(WEIGHT_FILE)))
        props["weights_" + check] = digest if check == "sha256" else digest[:8]
    helper.set_model_props(model, props)
    path = DIR / filename
    path.write_bytes(model.SerializeToString())
    if weight_name == WEIGHT_NAME:  # the checker wants the external file next to the graph
        onnx.checker.check_model(str(path))


(DIR / WEIGHT_NAME).write_bytes(WEIGHT_FILE)
write_fixture("toy_demucs.onnx")
write_fixture("toy_demucs_sha.onnx", "sha256")
write_fixture("toy_demucs_prefix.onnx", "prefix")
# Names the publisher's file but carries the toy file's digest: the engine must refuse it.
write_fixture("toy_demucs_pinned.onnx", "sha256", "955717e8-8726e21a.th")
