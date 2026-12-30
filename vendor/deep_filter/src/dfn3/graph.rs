//! The weights out of a network's graph, an ONNX file: a protobuf message,
//! of which this reads what the weights need (`onnx.proto`'s ModelProto,
//! GraphProto, NodeProto, AttributeProto and TensorProto).

use std::collections::HashMap;

use anyhow::{bail, ensure, Context, Result};

use super::{channels, Channels, CH};

/// A field's value. The numbers of fixed size aren't told apart: nothing
/// here needs one.
enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Fixed,
}

/// What's left to read of a message.
struct Message<'a>(&'a [u8]);

impl<'a> Message<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self
            .0
            .split_at_checked(count)
            .context("a network that ends early")?;
        self.0 = rest;
        Ok(taken)
    }

    /// Seven bits a byte, the lowest first, while the eighth is set.
    fn number(&mut self) -> Result<u64> {
        let mut number = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.take(1)?[0];
            number |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(number);
            }
        }
        bail!("a network with a number of over 64 bits")
    }

    /// The next field's number and value, until there is none.
    fn field(&mut self) -> Result<Option<(u64, Value<'a>)>> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let key = self.number()?;
        let value = match key & 7 {
            0 => Value::Number(self.number()?),
            1 => {
                self.take(8)?;
                Value::Fixed
            }
            2 => {
                let length = usize::try_from(self.number()?)?;
                Value::Bytes(self.take(length)?)
            }
            5 => {
                self.take(4)?;
                Value::Fixed
            }
            kind => bail!("a network with a field of kind {kind}"),
        };
        Ok(Some((key >> 3, value)))
    }
}

/// Weights as the file has them.
#[derive(Default)]
struct Tensor<'a> {
    name: &'a str,
    dims: Vec<usize>,
    /// 1 is f32.
    kind: u64,
    data: &'a [u8],
}

impl<'a> Tensor<'a> {
    fn read(message: &'a [u8]) -> Result<Self> {
        let mut tensor = Self::default();
        let mut message = Message(message);
        while let Some(field) = message.field()? {
            match field {
                (1, Value::Number(dim)) => tensor.dims.push(usize::try_from(dim)?),
                (1, Value::Bytes(dims)) => {
                    let mut dims = Message(dims);
                    while !dims.0.is_empty() {
                        tensor.dims.push(usize::try_from(dims.number()?)?);
                    }
                }
                (2, Value::Number(kind)) => tensor.kind = kind,
                (8, Value::Bytes(name)) => tensor.name = std::str::from_utf8(name)?,
                (9, Value::Bytes(data)) => tensor.data = data,
                _ => {}
            }
        }
        Ok(tensor)
    }
}

/// A graph's weights by the name of what they're given to, in the file's own
/// bytes.
pub(super) struct Graph<'a> {
    values: HashMap<&'a str, Tensor<'a>>,
    /// Each node's inputs, by its name.
    inputs: HashMap<&'a str, Vec<&'a str>>,
}

impl<'a> Graph<'a> {
    pub(super) fn read(model: &'a [u8]) -> Result<Self> {
        let mut graph = Self {
            values: HashMap::new(),
            inputs: HashMap::new(),
        };
        let mut found = false;
        let mut model = Message(model);
        while let Some(field) = model.field()? {
            if let (7, Value::Bytes(message)) = field {
                found = true;
                let mut message = Message(message);
                while let Some(field) = message.field()? {
                    match field {
                        (1, Value::Bytes(node)) => graph.node(node)?,
                        (5, Value::Bytes(tensor)) => {
                            let tensor = Tensor::read(tensor)?;
                            graph.values.insert(tensor.name, tensor);
                        }
                        _ => {}
                    }
                }
            }
        }
        ensure!(found, "a network without a graph");
        Ok(graph)
    }

    /// Takes a node's inputs, and a constant's weights.
    fn node(&mut self, message: &'a [u8]) -> Result<()> {
        let (mut name, mut constant, mut output) = ("", false, None);
        let (mut inputs, mut tensors) = (Vec::new(), Vec::new());
        let mut message = Message(message);
        while let Some(field) = message.field()? {
            match field {
                (1, Value::Bytes(input)) => inputs.push(std::str::from_utf8(input)?),
                (2, Value::Bytes(first)) if output.is_none() => {
                    output = Some(std::str::from_utf8(first)?);
                }
                (3, Value::Bytes(given)) => name = std::str::from_utf8(given)?,
                (4, Value::Bytes(kind)) => constant = kind == b"Constant",
                (5, Value::Bytes(attribute)) => {
                    let mut attribute = Message(attribute);
                    while let Some(field) = attribute.field()? {
                        if let (5, Value::Bytes(tensor)) = field {
                            tensors.push(tensor);
                        }
                    }
                }
                _ => {}
            }
        }
        if constant {
            for tensor in tensors {
                let output = output.context("a constant without a name")?;
                self.values.insert(output, Tensor::read(tensor)?);
            }
        }
        self.inputs.insert(name, inputs);
        Ok(())
    }

    /// The weights `node` takes as its input `at`, of the shape expected.
    pub(super) fn weights(&self, node: &str, at: usize, shape: &[usize]) -> Result<Vec<f32>> {
        let name = self
            .inputs
            .get(node)
            .and_then(|inputs| inputs.get(at))
            .with_context(|| format!("no {node} in the network"))?;
        let tensor = self
            .values
            .get(name)
            .with_context(|| format!("no weights for {node}"))?;
        let data = tensor.data.chunks_exact(4);
        ensure!(
            tensor.kind == 1
                && tensor.dims == shape
                && data.len() == shape.iter().product::<usize>(),
            "{node} has weights of shape {:?}, not {shape:?}",
            tensor.dims
        );
        Ok(data
            .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            .collect())
    }

    pub(super) fn bias(&self, node: &str) -> Result<Channels> {
        channels(&self.weights(node, 2, &[CH])?)
    }
}

/// How many weights and nodes `model` has, an error if tract reads any of
/// them otherwise: for the tests.
#[cfg(feature = "tract")]
pub fn read_as_tract_does(model: &[u8]) -> Result<usize> {
    use tract_onnx::pb::TensorProto;
    use tract_onnx::prelude::Framework;

    let ours = Graph::read(model)?;
    let theirs = tract_onnx::onnx().proto_model_for_read(&mut std::io::Cursor::new(model))?;
    let theirs = theirs.graph.context("a network without a graph")?;
    let (mut values, mut nodes) = (0, 0);
    let mut same = |name: &str, theirs: &TensorProto| -> Result<()> {
        let ours = ours
            .values
            .get(name)
            .with_context(|| format!("no {name}"))?;
        ensure!(
            ours.data == &theirs.raw_data[..]
                && i64::try_from(ours.kind)? == i64::from(theirs.data_type)
                && ours.dims.len() == theirs.dims.len()
                && ours
                    .dims
                    .iter()
                    .zip(&theirs.dims)
                    .all(|(ours, theirs)| i64::try_from(*ours).is_ok_and(|ours| ours == *theirs)),
            "{name} differs"
        );
        values += 1;
        Ok(())
    };
    for tensor in &theirs.initializer {
        same(&tensor.name, tensor)?;
    }
    for node in &theirs.node {
        if node.op_type == "Constant" {
            for tensor in node.attribute.iter().filter_map(|value| value.t.as_ref()) {
                same(&node.output[0], tensor)?;
            }
        }
        let inputs = ours.inputs.get(node.name.as_str());
        ensure!(
            inputs.is_some_and(|inputs| inputs.iter().eq(node.input.iter())),
            "{} differs",
            node.name
        );
        nodes += 1;
    }
    ensure!(
        values == ours.values.len() && nodes == ours.inputs.len(),
        "one reads more than the other"
    );
    Ok(values + nodes)
}
