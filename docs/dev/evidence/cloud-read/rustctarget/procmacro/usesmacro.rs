use mymacros::{Fields, make_answer, same};
make_answer!(answer);
#[derive(Fields)]
struct Point { x: u32, y: u32, z: u32 }
#[same]
fn main() {
    const _: () = assert!(Point::FIELDS == 3);
    let p = Point { x: answer(), y: 1, z: 2 };
    println!("{}", p.x + p.y + p.z);
}
