/// Input events the shell delivers to the engine (`AetherEngine::handle_event`).
#[derive(Clone, Debug)]
pub enum Event {
    MouseMove(f64, f64),
    MouseDown(f64, f64),
    MouseUp(f64, f64),
    /// The keys held from now on (bandy's `MOD_*`), said before a press (SR1949).
    Held(u8),
    /// A click of the middle button, and the keys held with it.
    Middle(f64, f64, u8),
    Scroll(f64, f64),
    KeyDown(String),
    Text(String),
    Resize(u32, u32),
}
