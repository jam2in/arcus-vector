use bson::RawDocument;
use usearch::ScalarKind;

use super::quant::Quantized;
use crate::memcached::engine::Elem;

pub struct VectorElem<'a> {
    pub elem: &'a Elem,
    kind: ScalarKind,
    meta_len: usize,
}

impl<'a> VectorElem<'a> {
    pub fn new(elem: &'a Elem, kind: ScalarKind) -> Option<Self> {
        let value = elem.value()?;
        let meta_len = u32::from_le_bytes(*value.first_chunk()?) as usize;

        Some(Self {
            elem,
            kind,
            meta_len,
        })
    }

    pub fn vkey(&self) -> Option<&'a [u8]> {
        self.elem.field()?.strip_prefix(b" ")
    }

    pub fn meta(&self) -> Option<&'a RawDocument> {
        RawDocument::from_bytes(self.elem.value()?.get(..self.meta_len)?).ok()
    }

    pub fn vector(&self) -> Option<Quantized> {
        Quantized::from_bytes(self.vector_bytes()?, self.kind)
    }

    pub fn vector_bytes(&self) -> Option<&'a [u8]> {
        self.elem.value()?.get(self.meta_len..)
    }

    pub fn same_vector(&self, other: &Self) -> Option<bool> {
        Some(self.vector_bytes()? == other.vector_bytes()?)
    }

    /// # Safety
    ///
    /// As for [`Elem::value_mut`].
    pub unsafe fn fill_meta(elem: &mut Elem, meta: &[u8]) -> Option<()> {
        // SAFETY: the caller's.
        let value = unsafe { elem.value_mut() }?;
        value.get_mut(..meta.len())?.write_copy_of_slice(meta);
        Some(())
    }

    /// # Safety
    ///
    /// As for [`Elem::value_mut`].
    pub unsafe fn fill_vector(elem: &mut Elem, vector: &[u8]) -> Option<()> {
        // SAFETY: the caller's.
        let value = unsafe { elem.value_mut() }?;
        let at = value.len().checked_sub(vector.len())?;
        value[at..].write_copy_of_slice(vector);
        Some(())
    }
}
