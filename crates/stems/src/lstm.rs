//! ONNX's bidirectional LSTM as one operation, for SCNet. tract unrolls an LSTM into a loop of general
//! products and reads and writes their results one number at a time; here each step is one product,
//! in the layout the kernels store directly. SCNet runs twice as fast with it.
use tract_onnx::pb::NodeProto;
use tract_onnx::prelude::*;
use tract_onnx::tract_core::tract_linalg::{
    mmm::{AsInputValue, FusedSpec, MMMInputValue, MatMatMul, Query},
    pack::PackedFormat,
    routines::Func,
    BinOp, MmmDispatch,
};
use tract_onnx::tract_hir::internal::*;

/// The batch is rounded up to this many columns: a kernel stores a tile in one go only into rows
/// of whole 128-byte blocks.
const COLUMNS: usize = 32;

pub fn build(ctx: &tract_onnx::model::ParsingContext, node: &NodeProto) -> TractResult<(Box<dyn InferenceOp>, Vec<String>)> {
    let plain = node.input.len() == 4 && node.output.len() == 1 && node.attribute.len() == 2 && node.get_attr_opt::<&str>("direction")? == Some("bidirectional");
    if !plain {
        return tract_onnx::ops::rec::lstm::lstm(ctx, node);
    }
    Ok((expand(Import), vec![]))
}

#[derive(Clone, Debug)]
struct Import;

impl Expansion for Import {
    fn name(&self) -> StaticName {
        "Lstm".into()
    }
    fn rules<'r, 'p: 'r, 's: 'r>(&'s self, s: &mut Solver<'r>, inputs: &'p [TensorProxy], outputs: &'p [TensorProxy]) -> InferenceResult {
        s.equals(&outputs[0].datum_type, &inputs[0].datum_type)?;
        s.equals(&outputs[0].rank, 4)?;
        s.equals(&outputs[0].shape[0], &inputs[0].shape[0])?;
        s.equals(&outputs[0].shape[1], &inputs[1].shape[0])?;
        s.equals(&outputs[0].shape[2], &inputs[0].shape[1])?;
        s.equals(&outputs[0].shape[3], &inputs[2].shape[2])
    }
    fn wire(&self, prefix: &str, model: &mut TypedModel, inputs: &[OutletId]) -> TractResult<TVec<OutletId>> {
        let weight = |i: usize| model.outlet_fact(inputs[i])?.konst.clone().context("LSTM weights must be constants");
        let (w, r, b) = (weight(1)?, weight(2)?, weight(3)?);
        let (hidden, channels) = (r.shape()[2], w.shape()[2]);
        let batch = model.outlet_fact(inputs[0])?.shape[1].to_usize()?;
        let query = Query { allow_extractor: false, ..Query::plain(f32::datum_type(), Some(4 * hidden), Some(channels), Some(batch)) };
        let (kernel, packing, _) = MmmDispatch::native().pick(&query).context("no matrix kernel for the LSTM")?;
        let directions = (0..2)
            .map(|d| {
                let pack = |t: &Tensor| kernel.packings()[packing].0.prepare_one_view(&t.view_at_prefix(&[d])?, 1, 0);
                let b = b.to_plain_array_view::<f32>()?.into_dimensionality::<tract_ndarray::Ix2>()?;
                let bias: Vec<f32> = (0..4 * hidden).map(|i| b[[d, i]] + b[[d, 4 * hidden + i]]).collect();
                Ok(Direction { w: pack(&w)?, r: pack(&r)?, bias: tensor1(&bias) })
            })
            .collect::<TractResult<_>>()?;
        model.wire_node(prefix, Lstm { hidden, kernel: (kernel, packing), directions }, &inputs[..1])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Direction {
    w: Box<dyn MMMInputValue>,
    r: Box<dyn MMMInputValue>,
    bias: Tensor,
}

/// `[steps, batch, channels]` to `[steps, 2, batch, hidden]`, starting from a state of zeros.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Lstm {
    hidden: usize,
    kernel: (Box<dyn MatMatMul>, usize),
    directions: Vec<Direction>,
}

impl Op for Lstm {
    fn name(&self) -> StaticName {
        "Lstm".into()
    }
    op_as_typed_op!();
}

impl TypedOp for Lstm {
    fn output_facts(&self, inputs: &[&TypedFact]) -> TractResult<TVec<TypedFact>> {
        let x = &inputs[0].shape;
        Ok(tvec!(f32::fact([x[0].clone(), 2.to_dim(), x[1].clone(), self.hidden.to_dim()])))
    }
    as_op!();
}

impl EvalOp for Lstm {
    op_out_of_plan!();
    fn eval(&self, _: &EvalContext, inputs: TVec<TValue>) -> TractResult<TVec<TValue>> {
        let (x, h, (kernel, packing)) = (&inputs[0], self.hidden, &self.kernel);
        let (steps, batch, channels) = (x.shape()[0], x.shape()[1], x.shape()[2]);
        let wide = batch.next_multiple_of(COLUMNS);
        let gate = h * wide;
        let format = kernel.packings()[*packing].1.downcast_ref::<PackedFormat>().context("a plainly packed side")?;
        let (sigmoid, tanh) = (Func::Sigmoid.ew_f32()?, Func::Tanh.ew_f32()?);
        let mut y = Tensor::zero::<f32>(&[steps, 2, batch, h])?;
        for (d, weights) in self.directions.iter().enumerate() {
            let mut xs = format.new_packed_buffer(channels, batch)?;
            let mut hs = format.new_packed_buffer(h, batch)?;
            let mut gates = Tensor::zero_aligned::<f32>(&[4 * h, wide], 128)?;
            let mut cell = vec![0f32; gate];
            for step in 0..steps {
                let t = if d == 0 { step } else { steps - 1 - step };
                format.repack_tensor_view(&mut xs, &x.view_at_prefix(&[t])?, 1, 0)?;
                unsafe {
                    let store = kernel.c_view(Some(0), Some(1)).wrap(&mut gates.view_mut());
                    let product = |a, b| FusedSpec::AddMatMul { a: AsInputValue::Borrowed(a), b: AsInputValue::Borrowed(b), packing: *packing };
                    kernel.run(4 * h, batch, &[product(&*weights.w, &xs), product(&*weights.r, &hs), FusedSpec::BinPerRow(weights.bias.view(), BinOp::Add), FusedSpec::Store(store)])?;
                }
                // ONNX's order: input, output, forget, new.
                let all = unsafe { gates.as_slice_mut_unchecked::<f32>() };
                let (squashed, new) = all.split_at_mut(3 * gate);
                sigmoid.run(squashed)?;
                tanh.run(new)?;
                let (input, rest) = squashed.split_at(gate);
                let (output, forget) = rest.split_at(gate);
                for i in 0..gate {
                    cell[i] = forget[i] * cell[i] + input[i] * new[i];
                }
                new.copy_from_slice(&cell);
                tanh.run(new)?;
                for (n, o) in new.iter_mut().zip(output) {
                    *n *= o;
                }
                let out = unsafe { &mut y.as_slice_mut_unchecked::<f32>()[(2 * t + d) * batch * h..][..batch * h] };
                for (b, row) in out.chunks_exact_mut(h).enumerate() {
                    for (o, n) in row.iter_mut().zip(new.chunks_exact(wide)) {
                        *o = n[b];
                    }
                }
                let (shape, strides) = ([h, batch], [wide as isize, 1]);
                let state = TensorView::from_bytes(&gates, 3 * gate * size_of::<f32>(), &shape, &strides)?;
                format.repack_tensor_view(&mut hs, &state, 0, 1)?;
            }
        }
        Ok(tvec!(y.into_tvalue()))
    }
}

#[cfg(test)]
mod tests {
    use tract_onnx::prelude::*;

    #[test]
    fn gives_what_tracts_own_lstm_gives() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/toy_lstm.onnx");
        let x: Vec<f32> = (0..9 * 33 * 5).map(|i| (i as f32 * 0.7).sin()).collect();
        let run = |fused: bool| {
            let mut onnx = tract_onnx::onnx();
            if fused {
                onnx.op_register.insert("LSTM", super::build);
            }
            let model = onnx.model_for_path(&path).unwrap().into_optimized().unwrap();
            assert_eq!(model.nodes().iter().any(|n| n.op_is::<super::Lstm>()), fused);
            let x = Tensor::from_shape(&[9, 33, 5], &x).unwrap();
            let y = model.into_runnable().unwrap().run(tvec!(x.into())).unwrap().remove(0);
            assert_eq!(y.shape(), [9, 2, 33, 7]);
            y.try_as_plain_ram().unwrap().as_slice::<f32>().unwrap().to_vec()
        };
        let (got, want) = (run(true), run(false));
        assert!(want.iter().any(|y| y.abs() > 0.1));
        assert!(got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-5));
    }
}
