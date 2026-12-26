//! A minimal protobuf reader, for the two formats read here (extension repositories and Mihon's backups): the fields
//! of one message, in order, without a schema.

/// What is wrong with a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtoError(pub &'static str);

impl std::fmt::Display for ProtoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ProtoError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    Varint(u64),
    /// Text, bytes or a message inside this one.
    Bytes(&'a [u8]),
    Fixed32(u32),
    Fixed64(u64),
}

pub struct Fields<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Fields<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Fields { b, at: 0 }
    }

    fn varint(&mut self) -> Result<u64, ProtoError> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = *self.b.get(self.at).ok_or(ProtoError("cut off in a number"))?;
            self.at += 1;
            v |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(ProtoError("a number too long"))
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], ProtoError> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.b.len()).ok_or(ProtoError("cut off in a field"))?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }

    fn field(&mut self) -> Result<(u64, Value<'a>), ProtoError> {
        let little = |b: &[u8]| b.iter().rev().fold(0u64, |v, &x| v << 8 | u64::from(x));
        let key = self.varint()?;
        let v = match key & 7 {
            0 => Value::Varint(self.varint()?),
            1 => Value::Fixed64(little(self.take(8)?)),
            2 => {
                let n = usize::try_from(self.varint()?).map_err(|_| ProtoError("a field too long"))?;
                Value::Bytes(self.take(n)?)
            }
            5 => Value::Fixed32(little(self.take(4)?) as u32),
            _ => return Err(ProtoError("unknown wire type")),
        };
        Ok((key >> 3, v))
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Result<(u64, Value<'a>), ProtoError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.at >= self.b.len() {
            return None;
        }
        let field = self.field();
        if field.is_err() {
            // Stop after an error instead of reading garbage.
            self.at = self.b.len();
        }
        Some(field)
    }
}

/// Text, spaces around it dropped.
pub fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim().to_owned()
}

/// Writing messages: backups, and tests.
pub mod write {
    pub fn varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return;
            }
            out.push(b | 0x80);
        }
    }

    pub fn bytes(n: u64, bytes: &[u8], out: &mut Vec<u8>) {
        varint(n << 3 | 2, out);
        varint(bytes.len() as u64, out);
        out.extend_from_slice(bytes);
    }

    pub fn num(n: u64, v: u64, out: &mut Vec<u8>) {
        varint(n << 3, out);
        varint(v, out);
    }

    pub fn float(n: u64, v: f32, out: &mut Vec<u8>) {
        varint(n << 3 | 5, out);
        out.extend_from_slice(&v.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_in_order_and_errors_end_it() {
        let mut b = Vec::new();
        write::num(1, 300, &mut b);
        write::bytes(2, b" hi ", &mut b);
        write::float(3, 1.5, &mut b);
        let got: Vec<_> = Fields::new(&b).map(|f| f.expect("field")).collect();
        assert_eq!(got, [(1, Value::Varint(300)), (2, Value::Bytes(b" hi ")), (3, Value::Fixed32(1.5f32.to_bits()))]);
        assert_eq!(text(b" hi "), "hi");
        let cut: Vec<_> = Fields::new(&b[..b.len() - 1]).collect();
        assert_eq!((cut.len(), cut[2]), (3, Err(ProtoError("cut off in a field"))));
        assert_eq!(Fields::new(&[0xff; 12]).collect::<Vec<_>>(), [Err(ProtoError("a number too long"))]);
    }
}
