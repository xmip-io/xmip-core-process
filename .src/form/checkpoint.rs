//! Leave the ordered member IDs in their original checkpoint until Combine.
//! The caller keeps this beside the Instance for exactly one turn.
use super::{FORM_VERSION, FORMS, Instance, rewrite_instance};
use codec::{CodecError, cursor::Cursor, form::opened, writer::ByteWriter};
use std::ops::Range;

/// The saved Instance and the part of its Batch still held in encoded form.
#[derive(Debug, Default)]
pub struct Checkpoint {
    body: Vec<u8>,
    members: Range<usize>,
}

impl Checkpoint {
    /// Open an existing checkpoint, retaining its Batch in the original allocation.
    /// Use the returned Instance with this checkpoint through the turn.
    ///
    /// # Errors
    /// The form is unknown, malformed or incomplete.
    pub fn open(body: Vec<u8>) -> Result<(Self, Instance), CodecError> {
        let mut checkpoint = Self {
            body,
            ..Self::default()
        };
        let instance = checkpoint.restore()?;
        Ok((checkpoint, instance))
    }

    /// Restore the turn's original state, even after consuming its members.
    ///
    /// # Errors
    /// The saved form is invalid.
    pub fn rollback(&mut self) -> Result<Instance, CodecError> {
        if self.body.is_empty() {
            return Ok(Instance::new());
        }
        self.restore()
    }

    fn restore(&mut self) -> Result<Instance, CodecError> {
        let mut input = Cursor::new(&self.body);
        opened(&mut input, FORM_VERSION, FORMS)?;
        let instance = Instance::read_with(&mut input, |cursor| {
            let bytes = usize::try_from(cursor.varint()?)
                .ok()
                .and_then(|n| n.checked_mul(size_of::<u128>()))
                .ok_or_else(|| CodecError::new("Batch size exceeds address space"))?;
            let start = cursor.position();
            cursor.take(bytes)?;
            self.members = start..cursor.position();
            Ok(Vec::new())
        })?;
        if !input.is_empty() {
            return Err(CodecError::new("bytes left after Instance"));
        }
        Ok(instance)
    }

    pub(crate) fn count(&self) -> usize {
        self.members.len() / size_of::<u128>()
    }

    /// Drain the prior members in Ledger order before the current turn's IDs.
    pub fn members(&mut self) -> impl Iterator<Item = u128> + '_ {
        let range = std::mem::take(&mut self.members);
        self.body[range]
            .as_chunks::<16>()
            .0
            .iter()
            .copied()
            .map(u128::from_be_bytes)
    }

    pub(crate) fn expand(&mut self, instance: &mut Instance) {
        if self.count() != 0 {
            instance.batch = self.members().chain(instance.batch.drain(..)).collect();
        }
    }

    /// Write the same binary form. Move earlier members only if the header
    /// changed size, for example when a count needs another varint byte.
    #[must_use]
    pub fn finish(mut self, instance: &Instance) -> Vec<u8> {
        if self.count() == 0 {
            return rewrite_instance(instance, self.body);
        }
        // Encode the small changing fields first. Appending directly to an
        // exactly sized Ledger read could double a very large allocation.
        let mut fields = Vec::with_capacity(
            self.body.len() - self.members.len() + size_of_val(instance.batch.as_slice()),
        );
        fields.byte(FORM_VERSION);
        instance.write_head(&mut fields);
        fields.varint((self.count() + instance.batch.len()) as u64);
        let boundary = fields.len();
        for id in &instance.batch {
            fields.u128_be(*id);
        }
        instance.write_tail(&mut fields);
        let (head, tail) = fields.split_at(boundary);
        let end = fields.len() + self.members.len();
        if self.body.len() < end {
            self.body.reserve_exact(end - self.body.len());
            self.body.resize(end, 0);
        }
        if self.members.start != boundary {
            self.body.copy_within(self.members, boundary);
        }
        self.body.truncate(end);
        self.body[..boundary].copy_from_slice(head);
        self.body[end - tail.len()..].copy_from_slice(tail);
        self.body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form;

    #[test]
    fn one_more_member_does_not_double_the_checkpoint_allocation() {
        let mut full = Instance::new();
        full.batch = (0..65_536).collect();
        let body = form::instance(&full).into_boxed_slice().into_vec();
        let size = body.len();
        let (stored, mut partial) = Checkpoint::open(body).expect("checkpoint");
        partial.batch.push(65_536);
        full.batch.push(65_536);
        let result = stored.finish(&partial);
        assert_eq!(result.len(), size + size_of::<u128>());
        assert!(result.capacity() < 2 * size);
        assert_eq!(result, form::instance(&full));
    }

    #[test]
    fn malformed_checkpoints_are_refused_and_header_changes_preserve_every_id() {
        let mut full = Instance::new();
        full.batch = vec![1, u128::MAX, 42];
        let mut bytes = form::instance(&full);
        for end in 0..bytes.len() {
            assert!(Checkpoint::open(bytes[..end].to_vec()).is_err());
        }
        bytes.push(0);
        assert!(Checkpoint::open(bytes).is_err());
        for width in [1024, 1] {
            let (stored, mut partial) =
                Checkpoint::open(form::instance(&full)).expect("checkpoint");
            full.keys = vec![(2, "k".repeat(width))];
            partial.keys.clone_from(&full.keys);
            assert_eq!(stored.finish(&partial), form::instance(&full));
        }
    }
}
