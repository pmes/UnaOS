use unaos_abi as abi;

use crate::io;
use crate::sys::pal::cvt;

pub type Pipe = crate::sys::pal::handle::Handle;

pub fn pipe() -> io::Result<(Pipe, Pipe)> {
    let mut ends = [0; 2];
    cvt(abi::pipe(&mut ends))?;
    let [reader, writer] = ends.map(|h| Pipe::from_answer(h as i64));
    Ok((reader?, writer?))
}
