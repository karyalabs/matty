//! Colors that a server's settings and channels name.

/// A CSS color as Mattermost themes write them: `#rgb`, `#rrggbb`,
/// `#rrggbbaa`, `rgb(r, g, b)` or `rgba(r, g, b, a)`. The parts are red,
/// green, blue and alpha, each from 0 to 1.
pub fn parse(value: &str) -> Option<[f32; 4]> {
    let value = value.trim().to_ascii_lowercase();
    if let Some(hex) = value.strip_prefix('#') {
        let digits: Vec<u8> = hex
            .chars()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<_>>()?;
        let pair = |i: usize| f32::from(digits[i] * 16 + digits[i + 1]) / 255.;
        let single = |i: usize| f32::from(digits[i] * 17) / 255.;
        return match digits.len() {
            3 => Some([single(0), single(1), single(2), 1.]),
            6 | 8 => Some([
                pair(0),
                pair(2),
                pair(4),
                if digits.len() == 8 { pair(6) } else { 1. },
            ]),
            _ => None,
        };
    }
    let inner = value
        .strip_prefix("rgba(")
        .or_else(|| value.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let parts: Vec<f32> = inner
        .split(',')
        .map(|part| part.trim().parse::<f32>().ok())
        .collect::<Option<_>>()?;
    let channel = |v: f32| (v / 255.).clamp(0., 1.);
    match parts.as_slice() {
        [r, g, b] => Some([channel(*r), channel(*g), channel(*b), 1.]),
        [r, g, b, a] => Some([channel(*r), channel(*g), channel(*b), a.clamp(0., 1.)]),
        _ => None,
    }
}

/// Whether black reads better than white on a color, as the official client
/// picks a banner's words.
pub fn takes_black([r, g, b, _]: [f32; 4]) -> bool {
    0.299 * r + 0.587 * g + 0.114 * b > 0.5
}
