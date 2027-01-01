//! Scales a picture down with the processor's vector instructions.
//!
//! This is a crate of its own because `fast_image_resize` is generic: its
//! code is compiled in the crate that calls it, and `Cargo.toml` can only
//! optimize a whole crate in a development build. Inside `matty-app`, which
//! stays unoptimized there, it took a third of the time of the app's tests.

use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images};

/// Scales `from`, RGBA pixels of a picture `from_size` wide and high, into
/// `to`. With `see_through`, colors are weighed by their opacity, or the
/// color behind a clear pixel would bleed into the edge beside it.
///
/// # Errors
///
/// When a slice does not hold as many pixels as its size says.
pub fn shrink(
    from: &[u8],
    from_size: (u32, u32),
    to: &mut [u8],
    to_size: (u32, u32),
    see_through: bool,
) -> Result<(), String> {
    let from = images::ImageRef::new(from_size.0, from_size.1, from, PixelType::U8x4)
        .map_err(|error| error.to_string())?;
    let mut to = images::Image::from_slice_u8(to_size.0, to_size.1, to, PixelType::U8x4)
        .map_err(|error| error.to_string())?;
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
        .use_alpha(see_through);
    Resizer::new()
        .resize(&from, &mut to, &options)
        .map_err(|error| error.to_string())
}
