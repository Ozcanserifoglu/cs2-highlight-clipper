//! Small vector and angle helpers.

/// Eye height above the feet when standing / fully crouched (world units).
pub const EYE_STANDING: f32 = 64.0;
pub const EYE_CROUCHED: f32 = 46.0;

pub fn eye_height(duck: f32) -> f32 {
    EYE_STANDING + (EYE_CROUCHED - EYE_STANDING) * duck.clamp(0.0, 1.0)
}

/// Wrap any angle into -180..180.
pub fn wrap_deg(a: f32) -> f32 {
    let mut a = (a + 180.0) % 360.0;
    if a < 0.0 {
        a += 360.0;
    }
    a - 180.0
}

/// Unit view direction for Source pitch/yaw in degrees (pitch positive = down).
pub fn view_dir(pitch: f32, yaw: f32) -> [f32; 3] {
    let (p, y) = (pitch.to_radians(), yaw.to_radians());
    [p.cos() * y.cos(), p.cos() * y.sin(), -p.sin()]
}

pub fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn len(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

pub fn len_xy(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}

/// Angle in degrees between two vectors (0 when either is zero length).
pub fn angle_between(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (la, lb) = (len(a), len(b));
    if la == 0.0 || lb == 0.0 {
        return 0.0;
    }
    let dot = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / (la * lb);
    dot.clamp(-1.0, 1.0).acos().to_degrees()
}

/// Angular distance between two view directions given as pitch/yaw.
pub fn view_delta(p1: f32, y1: f32, p2: f32, y2: f32) -> f32 {
    angle_between(view_dir(p1, y1), view_dir(p2, y2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_keeps_range() {
        assert!((wrap_deg(181.0) - -179.0).abs() < 1e-4);
        assert!((wrap_deg(-181.0) - 179.0).abs() < 1e-4);
        assert!((wrap_deg(360.0)).abs() < 1e-4);
        assert!((wrap_deg(45.0) - 45.0).abs() < 1e-4);
    }

    #[test]
    fn view_dir_axes() {
        let d = view_dir(0.0, 90.0);
        assert!(d[0].abs() < 1e-5 && (d[1] - 1.0).abs() < 1e-5);
        let down = view_dir(90.0, 0.0);
        assert!((down[2] + 1.0).abs() < 1e-5);
    }

    #[test]
    fn view_delta_is_symmetric_and_handles_wrap() {
        assert!((view_delta(0.0, 179.0, 0.0, -179.0) - 2.0).abs() < 1e-3);
        assert!((view_delta(10.0, 0.0, 0.0, 0.0) - 10.0).abs() < 1e-3);
    }
}
