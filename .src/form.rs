//! The binary forms a Work Process crosses in: its [`Program`] inside the
//! unit, its [`Instance`] in the Ledger, and a turn's event and acts over
//! the C ABI (`include/xmip_module.h` section 13). Each opens with its
//! version (`codec::form::numbered`), so a form written by a later Xmip is
//! refused in words, never misread. Each is a [`Form`],
//! `xmip-core-library-codec`'s one binary form, written with its fields, as
//! a Message's and a Journey's forms are.

mod checkpoint;
mod compiled_form;
mod instance_form;
pub use checkpoint::Checkpoint;
mod program_form;
mod turn_form;

use codec::cursor::Cursor;
use codec::form::{Form, from_numbered, numbered};
use codec::writer::ByteWriter;
use codec::{CodecError, field};

pub use compiled_form::{Compilation, read_compiled, write_compiled};
pub use turn_form::{Answer, read_acts, read_turn, write_acts, write_turn};

use crate::instance::Instance;
use crate::program::Program;

/// The version every form here opens with: 2 since an Instance keeps
/// values of its own and its history, and a program declares them and a
/// step sets them (ADR-0066, amendment 2026-11-25), so a unit or an
/// Instance of version 1 is refused in words, never misread.
pub const FORM_VERSION: u8 = 2;

/// What a form of another version is called where it is refused.
pub(crate) const FORMS: &str = "a Work Process's bytes";

/// `value` in its form ([`Form`], `xmip-core-library-codec`'s), after the
/// version (`codec::form::numbered`).
#[must_use]
pub fn written<T: Form>(value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    numbered(&mut out, FORM_VERSION, value);
    out
}

/// A value [`written`] wrote, every byte of it read.
///
/// # Errors
/// Another version, bytes cut short or left over, or a value no `T` is.
pub fn read<T: Form>(bytes: &[u8]) -> Result<T, CodecError> {
    from_numbered(bytes, FORM_VERSION, FORMS)
}

/// A program's form.
#[must_use]
pub fn program(program: &Program) -> Vec<u8> {
    written(program)
}

/// An Instance's form.
#[must_use]
pub fn instance(instance: &Instance) -> Vec<u8> {
    rewrite_instance(instance, Vec::new())
}

/// Reuse the preceding checkpoint while writing exactly the same Instance form.
#[must_use]
pub fn rewrite_instance(instance: &Instance, mut buffer: Vec<u8>) -> Vec<u8> {
    buffer.clear();
    numbered(&mut buffer, FORM_VERSION, instance);
    buffer
}

pub(crate) fn number(out: &mut Vec<u8>, value: u32) {
    out.varint(u64::from(value));
}

#[expect(
    clippy::map_err_ignore,
    reason = "a conversion out of range says nothing the refusal does not"
)]
pub(crate) fn read_number(cursor: &mut Cursor<'_>) -> Result<u32, CodecError> {
    u32::try_from(cursor.varint()?).map_err(|_| CodecError::new("a number past 32 bits"))
}

pub(crate) fn numbers(out: &mut Vec<u8>, values: &[u32]) {
    field::many(out, values, |out, value| number(out, *value));
}

pub(crate) fn read_numbers(cursor: &mut Cursor<'_>) -> Result<Vec<u32>, CodecError> {
    field::read_many(cursor, read_number)
}

pub(crate) fn texts(out: &mut Vec<u8>, values: &[String]) {
    field::many(out, values, |out, value| field::text(out, value));
}

pub(crate) fn read_texts(cursor: &mut Cursor<'_>) -> Result<Vec<String>, CodecError> {
    field::read_many(cursor, field::read_text)
}

pub(crate) fn pairs(out: &mut Vec<u8>, values: &[(String, String)]) {
    field::many(out, values, |out, (name, value)| {
        field::text(out, name);
        field::text(out, value);
    });
}

pub(crate) fn read_pairs(cursor: &mut Cursor<'_>) -> Result<Vec<(String, String)>, CodecError> {
    field::read_many(cursor, |cursor| {
        Ok((field::read_text(cursor)?, field::read_text(cursor)?))
    })
}

pub(crate) fn unknown(what: &str, tag: u8) -> CodecError {
    CodecError::new(format!("no {what} is numbered {tag}"))
}
