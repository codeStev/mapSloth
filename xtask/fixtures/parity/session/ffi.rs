// UniFFI mirrors of other crates' types: not view state.
#[uniffi::remote(Record)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
