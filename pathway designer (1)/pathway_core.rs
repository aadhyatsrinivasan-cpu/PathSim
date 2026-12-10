#[no_mangle]
pub extern "C" fn midpoint_x(left: f64, right: f64) -> f64 {
    (left + right) / 2.0
}

#[no_mangle]
pub extern "C" fn midpoint_y(top: f64, bottom: f64) -> f64 {
    (top + bottom) / 2.0
}

#[no_mangle]
pub extern "C" fn next_id(highest_existing: u32) -> u32 {
    highest_existing.saturating_add(1)
}

#[no_mangle]
pub extern "C" fn clamp(value: f64, minimum: f64, maximum: f64) -> f64 {
    value.max(minimum).min(maximum)
}
