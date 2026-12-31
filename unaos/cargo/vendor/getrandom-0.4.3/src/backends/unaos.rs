//! Implementation for UnaOS
use crate::{util::uninit_slice_fill_zero, Error};
use core::mem::MaybeUninit;

pub use crate::util::{inner_u32, inner_u64};

#[inline]
pub fn fill_inner(dest: &mut [MaybeUninit<u8>]) -> Result<(), Error> {
    for chunk in dest.chunks_mut(unaos_abi::GETRANDOM_MAX) {
        let mut chunk = uninit_slice_fill_zero(chunk);
        while !chunk.is_empty() {
            let ret = unaos_abi::get_random(chunk);
            match usize::try_from(ret) {
                Ok(0) => return Err(Error::UNEXPECTED),
                Ok(len) => chunk = chunk.get_mut(len..).ok_or(Error::UNEXPECTED)?,
                Err(_) => {
                    let code = i32::try_from(ret).map_err(|_| Error::UNEXPECTED)?;
                    return Err(Error::from_neg_error_code(code));
                }
            }
        }
    }
    Ok(())
}
