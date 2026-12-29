//! What a design format answers a compile with, as it crosses the C ABI
//! (`xmip_module.h` section 16): the program, or every refusal.

use codec::cursor::Cursor;
use codec::form::{Form, opened};
use codec::writer::ByteWriter;
use codec::{CodecError, field};

use super::{FORM_VERSION, FORMS, unknown};
use crate::design::Refusal;
use crate::program::Program;

/// What a design compiles to: its program, or each refusal by the element
/// it names.
pub type Compilation = Result<Program, Vec<Refusal>>;

impl Form for Refusal {
    fn write(&self, out: &mut Vec<u8>) {
        field::text(out, &self.at);
        field::text(out, &self.why);
    }

    fn read(cursor: &mut Cursor<'_>) -> Result<Self, CodecError> {
        Ok(Self {
            at: field::read_text(cursor)?,
            why: field::read_text(cursor)?,
        })
    }
}

/// `compiled` in its form.
#[must_use]
pub fn write_compiled(compiled: &Compilation) -> Vec<u8> {
    let mut out = vec![FORM_VERSION];
    match compiled {
        Ok(program) => {
            out.byte(0);
            program.write(&mut out);
        }
        Err(refusals) => {
            out.byte(1);
            field::many(&mut out, refusals, |out, refusal| refusal.write(out));
        }
    }
    out
}

/// What [`write_compiled`] wrote.
///
/// # Errors
/// As [`super::read`]; and refusals that hold none, which say neither what
/// the design compiles to nor why it does not.
pub fn read_compiled(bytes: &[u8]) -> Result<Compilation, CodecError> {
    let mut cursor = Cursor::new(bytes);
    opened(&mut cursor, FORM_VERSION, FORMS)?;
    let compiled = match cursor.byte()? {
        0 => Ok(Program::read(&mut cursor)?),
        1 => Err(field::read_many(&mut cursor, Refusal::read)?),
        tag => return Err(unknown("compilation", tag)),
    };
    if !cursor.is_empty() {
        return Err(CodecError::new("bytes left after a compilation"));
    }
    if compiled.as_ref().is_err_and(Vec::is_empty) {
        return Err(CodecError::new("a compilation refused with no refusal"));
    }
    Ok(compiled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_compilation_crosses_whole_and_bytes_that_are_none_are_refused() {
        let refused: Compilation = Err(vec![Refusal::new("S", "leads nowhere")]);
        let program: Compilation = Ok(Program {
            name: "Orders".to_string(),
            nodes: Vec::new(),
            scopes: Vec::new(),
            starts: Vec::new(),
            sets: Vec::new(),
            values: Vec::new(),
        });
        for compiled in [&refused, &program] {
            let bytes = write_compiled(compiled);
            assert_eq!(read_compiled(&bytes).as_ref(), Ok(compiled));
            for cut in 0..bytes.len() {
                let read = read_compiled(&bytes[..cut]);
                assert!(read.is_err(), "cut at {cut}: {read:?}");
            }
            let mut longer = bytes;
            longer.push(0);
            let read = read_compiled(&longer);
            assert!(read.is_err(), "{read:?}");
        }
        for hostile in [
            vec![FORM_VERSION, 2],
            vec![FORM_VERSION, 1, 0],
            vec![FORM_VERSION, 1, 0xff, 0xff, 0xff, 0xff, 0x0f],
        ] {
            let read = read_compiled(&hostile);
            assert!(read.is_err(), "{hostile:?}: {read:?}");
        }
    }
}
