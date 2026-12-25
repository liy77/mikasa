#[no_mangle]
pub extern "C" fn mika_sqrt(x: f64) -> f64 { libm::sqrt(x) }
#[no_mangle]
pub extern "C" fn mika_pow(x: f64, y: f64) -> f64 { libm::pow(x,y) }
